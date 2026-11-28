//! Plays each game by script, without a window, for profile-guided optimization of the demo build
//! (the profile this run writes tells the compiler which paths are hot). Not part of the demo.
//!
//! It drives the real server, client, mesher and renderer through what a player does: walking,
//! flying, building, ships, joints, the map, other levels, the planet from far out, a game of
//! 2048 and of Eels, and a game over the network. It asserts nothing; it only has to run the paths.
//!
//! `voxunami_training [SCENARIO...]` (all of the training ones when none is named). `bench` is not one of them: it times the
//! frames of a player who stands, walks and flies, and says the times.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use game_shell::following::{GridFollower, PoseFollower, TickClock, TurnFollower};
use game_shell::host::{HostSettings, ServerThread, build_server_with, connect_to, listen_on};
use game_shell::screen::ScreenText;
use game_shell::session::{Mode, Session};
use game_shell::view::{
    apply_occupancy, apply_updates, camera_at, configure_renderer, light_the_scene,
    show_entity_boxes, show_other_players, show_screen,
};
use game_shell::{GameContent, GameDefinition, Identity, KeyCode, client_plugin::MouseButton};
use glam::DVec3;
use namespaced_id::NamespacedId;
use plugin_host::{Phase, Plugin, Registrar, SystemSpec};
use renderer::{AdapterPreference, GraphicsContext, VoxelRenderer};
use server::{GridView, Server, ServerWorld, ShipSettings};
use transport::Connection;
use transport::loopback::LoopbackConnector;
use voxel_space::{
    FaceDirection, GridId, GridPose, LevelIndex, Orientation, VoxelCoordinate, WorldPosition,
};
use voxunami_2048::game::Game2048;
use voxunami_cave::content::{
    CaveContent, dev_axle_joint_id, dev_ball_joint_id, dev_command_seat_id, dev_hinge_joint_id,
    dev_rocket_engine_id,
};
use voxunami_cave::game::{Cave, request_block};
use voxunami_cave::placement::turn_carrying;
use voxunami_eels::game::Eels;
use world_storage::MemoryShipFiles;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const SEED: u64 = 2024;

/// The first voxel of air over the pole of the planet of the world of [`SEED`], where a new player lands. (Coordinates near the origin are deep inside the planet,
/// where its pull is that of a point and enormous: nothing is played there.)
const GROUND: i128 = 63_682;

/// A Cave player where a new one starts: on the ground at the top of the planet. (The server lands only a player who begins at exactly the game's own start.)
fn at_the_spawn(view_radius: i128, yaw: f64, pitch: f64) -> World<Cave> {
    World::<Cave>::new(view_radius, Cave::default_camera().position, yaw, pitch)
}

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    // (As the game's own program does, so that frames are timed as a player sees them.)
    game_shell::in_the_foreground();
    let named: Vec<String> = std::env::args().skip(1).collect();
    let wanted = |name: &str| named.is_empty() || named.iter().any(|one| one == name);
    let scenarios: [(&str, fn()); 7] = [
        ("walk", walk_and_build),
        ("fly", fly_far_and_look),
        ("ships", ships_and_joints),
        ("levels", levels_light_and_fire),
        ("eels", eels),
        ("merge", merge_2048),
        ("network", network),
    ];
    if named.iter().any(|one| one == "bench") {
        bench();
        return;
    }
    for (name, scenario) in scenarios {
        if wanted(name) {
            let started = Instant::now();
            println!("== {name}");
            scenario();
            println!("== {name} done in {:.1} s", started.elapsed().as_secs_f64());
        }
    }
}

/// Something to do to the server's world, inside the server.
type Action = Box<dyn FnOnce(&mut ServerWorld) + Send>;

/// Runs what it is given, one in each tick, before the rules.
struct Script {
    actions: Arc<Mutex<VecDeque<Action>>>,
}

impl Plugin for Script {
    fn id(&self) -> NamespacedId {
        "training:script".parse().unwrap()
    }

    fn register(&self, registrar: &mut Registrar<'_>) {
        let actions = Arc::clone(&self.actions);
        registrar.system(
            SystemSpec::new("training:run_the_script", Phase::Decide),
            move |context| {
                let next = actions.lock().unwrap().pop_front();
                if let Some(action) = next {
                    action(context.world());
                }
            },
        );
    }
}

/// A server stepped by this program, and one player in front of a renderer, drawn as the window draws.
struct World<G: GameDefinition> {
    server: Server,
    #[expect(dead_code, reason = "kept so that more players could join")]
    connector: LoopbackConnector,
    actions: Arc<Mutex<VecDeque<Action>>>,
    player: Player<G>,
    frames: u64,
    /// How much of each stretch of play is played: the profile needs the paths run, not for long.
    pace: f64,
    started: Instant,
}

impl<G: GameDefinition> World<G> {
    fn new(view_radius: i128, position: [f64; 3], yaw: f64, pitch: f64) -> Self {
        let content = G::new_content();
        let world = content.new_world(SEED);
        let actions = Arc::new(Mutex::new(VecDeque::new()));
        let mut plugins = G::plugins(&content);
        plugins.push(Box::new(Script {
            actions: Arc::clone(&actions),
        }));
        let (mut server, connector) = build_server_with::<G>(
            &content,
            world,
            view_radius,
            plugins,
            Box::new(MemoryShipFiles::new()),
        )
        .expect("the server starts");
        server.set_ship_settings(ShipSettings::everywhere());
        let connection: Box<dyn Connection> = Box::new(connector.connect().expect("connects"));
        let player = Player::new(
            connection,
            view_radius,
            position,
            yaw,
            pitch,
            1,
            &mut || {
                server.step();
            },
        );
        let mut world = Self {
            server,
            connector,
            actions,
            player,
            frames: 0,
            pace: 0.6,
            started: Instant::now(),
        };
        world.run(1.0);
        world
    }

    /// Runs for this many seconds of game time (sixty frames a second, a server tick every other frame).
    fn run(&mut self, seconds: f64) {
        let frames = ((seconds * 60.0 * self.pace).round() as u64).max(1);
        for _ in 0..frames {
            self.frames += 1;
            if self.frames.is_multiple_of(2) {
                self.server.step();
            }
            self.player.frame();
        }
    }

    fn run_holding(&mut self, seconds: f64, keys: &[KeyCode]) {
        self.player.keys = keys.iter().copied().collect();
        self.run(seconds);
        self.player.keys.clear();
        self.run(0.1);
    }

    /// Walks and looks round: the mouse turns `yaw` and `pitch` radians over the time.
    fn run_looking(&mut self, seconds: f64, keys: &[KeyCode], yaw: f64, pitch: f64) {
        let frames = (seconds * 60.0) as u64;
        self.player.keys = keys.iter().copied().collect();
        let frames = ((frames as f64 * self.pace).round() as u64).max(1);
        for _ in 0..frames {
            self.player
                .session
                .camera
                .look_by(yaw / frames as f64, pitch / frames as f64);
            self.frames += 1;
            if self.frames.is_multiple_of(2) {
                self.server.step();
            }
            self.player.frame();
        }
        self.player.keys.clear();
    }

    fn command(&mut self, text: &str) {
        self.player.session.send_command(text);
        self.run(0.3);
        let at = self.started.elapsed().as_secs_f64();
        println!("  {at:7.1} s  {text}");
        for reply in self.player.session.take_command_replies() {
            println!("             -> {}", reply.lines().next().unwrap_or(""));
        }
    }

    fn press(&mut self, key: KeyCode) {
        self.player.session.key_pressed(key);
        self.run(0.15);
    }

    fn click(&mut self, button: MouseButton) {
        self.player.session.mouse_pressed(button);
        self.run(0.15);
    }

    fn look(&mut self, yaw_degrees: f64, pitch_degrees: f64) {
        let camera = &mut self.player.session.camera;
        let (yaw, pitch) = (camera.yaw, camera.pitch);
        camera.look_by(
            yaw_degrees.to_radians() - yaw,
            pitch_degrees.to_radians() - pitch,
        );
        self.run(0.1);
    }

    fn act(&mut self, action: impl FnOnce(&mut ServerWorld) + Send + 'static) {
        self.actions.lock().unwrap().push_back(Box::new(action));
        self.run(0.2);
    }
}

struct Player<G: GameDefinition> {
    session: Session<Box<dyn Connection>, G>,
    context: GraphicsContext,
    renderer: VoxelRenderer,
    keys: HashSet<KeyCode>,
    last_movement: Option<(NamespacedId, Vec<u8>)>,
    last_movement_sent: Instant,
    follower: PoseFollower,
    room_follower: TurnFollower,
    grid_followers: BTreeMap<GridId, GridFollower>,
    tick_clock: TickClock,
    last_frame: Instant,
    frames: u64,
    /// How many changes the view made for the renderer in the last frame.
    last_changes: usize,
    /// The times of the parts of each frame while a benchmark runs.
    timings: Option<Vec<FrameTimes>>,
}

/// Seconds of one frame: taking in the server's messages, updating the view, handing it to the renderer, encoding the picture,
/// and waiting for the graphics card.
#[derive(Clone, Copy, Debug)]
struct FrameTimes {
    advance: f64,
    update: f64,
    apply: f64,
    render: f64,
    wait: f64,
}

impl<G: GameDefinition> Player<G> {
    fn new(
        connection: Box<dyn Connection>,
        view_radius: i128,
        position: [f64; 3],
        yaw: f64,
        pitch: f64,
        who: u8,
        step: &mut dyn FnMut(),
    ) -> Self {
        let start = camera_at(position, yaw, pitch);
        let identity = Identity::from_secret([who; 32]);
        let mut session = Session::<_, G>::connect(
            connection,
            &identity,
            "player",
            Mode::Playing,
            view_radius,
            start,
            &mut *step,
        )
        .expect("joins");
        session.enable_level_detail();
        session.hold_hidden_pictures(game_shell::session::HELD_PICTURE_BUDGET);
        session.enable_occupancy();
        if let Some(detail) = G::grid_detail() {
            session.enable_grid_detail(detail);
        }
        let context = GraphicsContext::headless(AdapterPreference::HighPerformance)
            .expect("a graphics adapter");
        let mut renderer = VoxelRenderer::new(&context, wgpu::TextureFormat::Rgba8UnormSrgb);
        configure_renderer(
            &mut renderer,
            session.block_table(),
            session.package(),
            session.fog_radius_bricks(),
        );
        session.set_viewport_height(HEIGHT);
        session.set_viewport_width(WIDTH);
        session.send_pose();
        let updates = session.settle(&mut *step).expect("loads");
        apply_updates(&mut renderer, updates);
        apply_occupancy(&mut renderer, &mut session);
        let now = Instant::now();
        let ticks_per_second = session.client().world().server_info().ticks_per_second;
        Self {
            session,
            context,
            renderer,
            keys: HashSet::new(),
            last_movement: None,
            last_movement_sent: now,
            follower: PoseFollower::new(),
            room_follower: TurnFollower::new(),
            grid_followers: BTreeMap::new(),
            tick_clock: TickClock::new(ticks_per_second, now),
            last_frame: now,
            frames: 0,
            last_changes: 0,
            timings: None,
        }
    }

    /// One frame, as the window makes it (without the window).
    fn frame(&mut self) {
        let started = Instant::now();
        let now = started;
        let seconds = now.duration_since(self.last_frame).as_secs_f64().min(0.1);
        self.last_frame = now;
        if G::server_moves_players() {
            if let Some(message) = G::movement_message(&self.keys, &self.session.camera)
                && (self.last_movement.as_ref() != Some(&message)
                    || now.duration_since(self.last_movement_sent) >= Duration::from_millis(100))
            {
                self.session
                    .send_game_message(message.0.clone(), message.1.clone());
                self.last_movement = Some(message);
                self.last_movement_sent = now;
            }
            let _ = self.session.advance().expect("the server is there");
            let tick = self.session.client().world().world_clock();
            let seen = self.tick_clock.seen(tick, now);
            if let Some(pose) = self.session.own_server_pose() {
                self.session.camera.position =
                    self.follower.view_position_seen(pose.position, seen, now);
                if let Some(told) = self.session.own_server_frame_rotation() {
                    let turned = self.room_follower.view_orientation_seen(told, seen, now);
                    self.session.camera.frame_rotation =
                        glam::Quat::from_array(turned.components_single());
                }
            }
        } else {
            self.move_camera(seconds);
            if self.frames.is_multiple_of(3) {
                self.session.send_pose();
            }
            let _ = self.session.advance().expect("the server is there");
        }
        for text in self.session.take_chat_lines() {
            println!("  chat: {text}");
        }
        if self.session.view_mode() != game_shell::session::ViewMode::Body {
            self.session
                .fly_move_relative(DVec3::new(0.0, 0.0, -20.0 * seconds));
        }
        let advanced = Instant::now();
        let updates = self.session.update_view();
        self.last_changes = updates.len();
        let updated = Instant::now();
        apply_updates(&mut self.renderer, updates);
        apply_occupancy(&mut self.renderer, &mut self.session);
        let tick = self.session.client().world().world_clock();
        let seen = self.tick_clock.seen(tick, now);
        let grids = self.session.client().world().grids();
        for (id, ship) in grids.iter() {
            let pose = self
                .grid_followers
                .entry(id)
                .or_default()
                .view_pose_seen(ship.pose, seen, now);
            self.renderer.set_grid_pose(id, pose);
        }
        light_the_scene(&mut self.renderer, &self.session);
        show_other_players(&mut self.renderer, &self.session);
        show_entity_boxes(&mut self.renderer, &self.session);
        let screen = self.session.screen(&ScreenText::default());
        show_screen(&mut self.renderer, &screen, (WIDTH, HEIGHT), None);
        let camera = self.session.drawn_camera();
        let applied = Instant::now();
        self.renderer.render_offscreen(&camera, WIDTH, HEIGHT);
        let encoded = Instant::now();
        self.frames += 1;
        self.renderer.wait_for_gpu();
        if let Some(timings) = &mut self.timings {
            let seconds = |from: Instant, to: Instant| to.duration_since(from).as_secs_f64();
            timings.push(FrameTimes {
                advance: seconds(started, advanced),
                update: seconds(advanced, updated),
                apply: seconds(updated, applied),
                render: seconds(applied, encoded),
                wait: seconds(encoded, Instant::now()),
            });
        }
        // The workers that make terrain and meshes get their turn, as between the frames of a window.
        let spent = started.elapsed();
        if spent < Duration::from_millis(8) {
            std::thread::sleep(Duration::from_millis(8) - spent);
        }
        let _ = &self.context;
    }

    fn move_camera(&mut self, seconds: f64) {
        let held = |code: KeyCode| self.keys.contains(&code);
        let mut movement = DVec3::ZERO;
        if held(KeyCode::KeyW) {
            movement.z -= 1.0;
        }
        if held(KeyCode::KeyS) {
            movement.z += 1.0;
        }
        if held(KeyCode::KeyD) {
            movement.x += 1.0;
        }
        if held(KeyCode::KeyA) {
            movement.x -= 1.0;
        }
        let mut vertical = 0.0;
        if held(KeyCode::Space) {
            vertical += 1.0;
        }
        if held(KeyCode::ShiftLeft) {
            vertical -= 1.0;
        }
        let speed = 20.0 * if held(KeyCode::ControlLeft) { 4.0 } else { 1.0 };
        let camera = &mut self.session.camera;
        camera.move_relative(movement.normalize_or_zero() * speed * seconds);
        camera.move_in_world(DVec3::Y * vertical * speed * seconds);
    }
}

fn walk_and_build() {
    use KeyCode::*;
    let mut world = at_the_spawn(12, 0.0, -15.0);
    world.run(2.0);
    world.run_looking(5.0, &[KeyW], 1.5, 0.1);
    world.run_looking(4.0, &[KeyW, ControlLeft, Space], -2.0, -0.2);
    world.run_looking(4.0, &[KeyS, KeyD], 3.0, 0.0);
    world.look(0.0, -50.0);
    for key in [Digit1, Digit2, Digit3, Digit4, Digit5, Digit6] {
        world.press(key);
        world.click(MouseButton::Secondary);
        world.run_looking(0.4, &[], 0.3, 0.0);
    }
    for _ in 0..8 {
        world.click(MouseButton::Primary);
        world.run_looking(0.2, &[], -0.2, 0.0);
    }
    world.press(KeyC);
    world.click(MouseButton::Secondary);
    world.press(KeyC);
    world.click(MouseButton::Secondary);
    world.press(KeyE);
    world.run(0.5);
    world.press(KeyE);
    world.press(BracketRight);
    world.press(BracketRight);
    world.command("/help");
    world.command("/tp");
    world.player.session.send_chat("hello everyone");
    world.run(0.5);
    println!(
        "  {}",
        world.player.session.client_command(".help").lines().count()
    );
    println!("  {}", world.player.session.client_command(".time noon"));
    println!("  {}", world.player.session.client_command(".ambient 30"));
    world.run_looking(5.0, &[KeyW, ControlLeft], 2.5, 0.2);
    world.command("/tp base_blocks:great_river_widest");
    world.run_looking(6.0, &[KeyW, ControlLeft, Space], 2.0, 0.1);
}

fn fly_far_and_look() {
    use KeyCode::*;
    let mut world = at_the_spawn(12, 90.0, -10.0);
    world.command("/fly");
    world.run_looking(8.0, &[KeyW, ControlLeft], 1.0, 0.0);
    world.run_looking(6.0, &[Space, ControlLeft], 0.5, -0.8);
    world.run_looking(10.0, &[KeyW, ControlLeft], 2.0, 0.0);
    world.command(&format!("/tp 16 {} 16", GROUND + 2400));
    world.look(0.0, -45.0);
    world.run_looking(6.0, &[KeyW, ControlLeft], 1.5, -0.2);
    world.command("/tp 16 163710 16");
    world.look(0.0, -90.0);
    world.run_looking(8.0, &[KeyW], 1.0, 0.3);
    world.command(&format!("/tp 16 {} 16", GROUND + 60));
    world.run(2.0);
    // The map: gone round, zoomed in and out, locked on things, and the camera let go.
    world.press(KeyM);
    for step in 0..180 {
        world
            .player
            .session
            .orbit_by(0.05, if step < 90 { 0.004 } else { -0.004 });
        if step % 45 == 0 {
            world
                .player
                .session
                .orbit_zoom(if step < 90 { 3.0 } else { 0.2 });
        }
        world.run(1.0 / 20.0);
    }
    world.run_holding(3.0, &[KeyW]);
    world.press(Tab);
    world.run(1.0);
    world.press(KeyM);
    world.press(KeyV);
    world.run_looking(4.0, &[], 2.0, 0.2);
    world.press(KeyV);
    println!("  {}", world.player.session.client_command(".shadows off"));
    world.run(1.0);
    println!("  {}", world.player.session.client_command(".shadows on"));
    println!(
        "  {}",
        world.player.session.client_command(".pixelshadows on")
    );
    world.run(2.0);
    println!(
        "  {}",
        world.player.session.client_command(".pixelshadows off")
    );
    println!("  {}", world.player.session.client_command(".time 18:00"));
    world.run(2.0);
    println!(
        "  {}",
        world.player.session.client_command(".time midnight")
    );
    world.run(2.0);
}

fn pose(x: f64, y: f64, z: f64) -> GridPose {
    GridPose::new(WorldPosition::from_voxels([x, y, z]), Orientation::IDENTITY)
}

/// Runs `frames` frames and says the times of their parts: the mean, and the 95th percentile of the whole frame's work on the CPU.
fn measure<G: GameDefinition>(
    world: &mut World<G>,
    label: &str,
    frames: u64,
    keys: &[KeyCode],
    turn: f64,
) {
    world.player.timings = Some(Vec::with_capacity(frames as usize));
    world.player.keys = keys.iter().copied().collect();
    for _ in 0..frames {
        world.player.session.camera.look_by(turn, 0.0);
        world.run(1.0 / 60.0);
    }
    world.player.keys.clear();
    let timings = world.player.timings.take().expect("measuring");
    let mean = |part: fn(&FrameTimes) -> f64| {
        timings.iter().map(part).sum::<f64>() * 1000.0 / timings.len() as f64
    };
    let mut work: Vec<f64> = timings
        .iter()
        .map(|t| (t.advance + t.update + t.apply + t.render) * 1000.0)
        .collect();
    work.sort_by(f64::total_cmp);
    // (A frame that takes longer than a sixtieth of a second is one a screen that shows sixty a second sees late.)
    let late = work.iter().filter(|&&ms| ms > 1000.0 / 60.0).count();
    println!(
        "{label:<14} advance {:6.3}  update {:6.3}  apply {:6.3}  render {:6.3}  gpu wait {:6.3}  | cpu mean {:6.3}  p50 {:6.3}  p95 {:6.3}  max {:7.3} ms  late {late}",
        mean(|t| t.advance),
        mean(|t| t.update),
        mean(|t| t.apply),
        mean(|t| t.render),
        mean(|t| t.wait),
        work.iter().sum::<f64>() / work.len() as f64,
        work[work.len() / 2],
        work[(work.len() - 1) * 95 / 100],
        work[work.len() - 1],
    );
}

/// Teleports, then draws frames at sixty a second, as a window with vertical sync does, until the view has stopped changing: how long a new place takes to load.
fn arrive(world: &mut World<Cave>, command: &str) {
    world.player.session.send_command(command);
    let started = Instant::now();
    let (mut quiet, mut frames, mut last_change) = (0, 0u64, 0.0);
    let mut work = Vec::new();
    let mut loading = 0;
    while quiet < 60 && frames < 3600 {
        let before = Instant::now();
        world.player.timings = Some(Vec::new());
        world.run(1.0 / 60.0);
        for t in world.player.timings.take().into_iter().flatten() {
            work.push((t.advance + t.update + t.apply + t.render) * 1000.0);
        }
        frames += 1;
        if world.player.last_changes == 0 && world.player.session.mesher().pending_jobs() == 0 {
            quiet += 1;
        } else {
            quiet = 0;
            last_change = started.elapsed().as_secs_f64();
            loading = work.len();
        }
        let spent = before.elapsed();
        if spent < Duration::from_micros(16_667) {
            std::thread::sleep(Duration::from_micros(16_667) - spent);
        }
    }
    world.player.session.take_command_replies();
    // (The frames while the place loaded are the ones a player feels as stutters.)
    let during = &work[..loading];
    let worst = during.iter().copied().fold(0.0, f64::max);
    let late = during.iter().filter(|&&ms| ms > 1000.0 / 60.0).count();
    println!(
        "arriving at {command}: the view stopped changing after {last_change:.2} s; while it loaded {late} of {} frames were late, the worst {worst:.1} ms",
        during.len()
    );
}

fn bench() {
    use KeyCode::*;
    let started = Instant::now();
    let mut world = at_the_spawn(12, 0.0, -20.0);
    world.pace = 1.0;
    println!("loaded in {:.2} s", started.elapsed().as_secs_f64());
    world.command("/fly");
    world.run(3.0);
    let over_the_pole = format!("/tp 16 {} 16", GROUND + 30);
    for place in [
        "/tp voxunami_cave:planet 75 0",
        "/tp voxunami_cave:planet 70 120",
        over_the_pole.as_str(),
    ] {
        arrive(&mut world, place);
    }
    measure(&mut world, "still", 600, &[], 0.0);
    measure(&mut world, "turning", 600, &[], 0.01);
    measure(&mut world, "flying", 600, &[KeyW], 0.002);
    measure(&mut world, "flying fast", 600, &[KeyW, ControlLeft], 0.001);
    world.command(&format!("/tp 16 {} 16", GROUND + 2400));
    world.look(0.0, -45.0);
    world.run(3.0);
    measure(&mut world, "high up", 600, &[KeyW, ControlLeft], 0.003);
}

/// Where the ships of the script are built: over the spawn, out of the way of the ground.
const DECK: i128 = GROUND + 60;

/// High enough that the planet hardly pulls.
const SPACE: i128 = 200_000;

fn ships_and_joints() {
    use KeyCode::*;
    let mut world = World::<Cave>::new(8, [16.5, (DECK + 3) as f64, 16.5], 0.0, -45.0);
    let content = CaveContent::new();
    let registries = content.registries();
    let blocks = registries[0].1;
    let seat = blocks.raw_id_of(&dev_command_seat_id()).expect("seat");
    let engine = blocks.raw_id_of(&dev_rocket_engine_id()).expect("engine");
    let down: u32 = turn_carrying(FaceDirection::PositiveY, FaceDirection::NegativeY)
        .index()
        .into();
    let (stone, wood) = (content.blocks.stone, content.blocks.wood);
    let channel = content.block_channel();
    let orientation = content.orientation_channel();
    // (As a test of flying makes it: a deck with a command seat and four engines under its corners, held until its pilot sits.)
    world.act(move |server| {
        let grid = server
            .create_grid(LevelIndex::MAIN, pose(12.0, DECK as f64, 8.0))
            .expect("a ship");
        server.set_grid_held(grid, true).expect("held");
        let mut view = server.grid(grid).expect("the ship");
        for x in 0..8 {
            for z in 0..8 {
                view.set(channel, VoxelCoordinate::new(x, 0, z), stone)
                    .expect("a block");
            }
        }
        view.set(channel, VoxelCoordinate::new(3, 1, 3), seat)
            .expect("the seat");
        for (x, z) in [(1, 1), (6, 1), (1, 6), (6, 6)] {
            let at = VoxelCoordinate::new(x, -1, z);
            view.set(channel, at, engine).expect("an engine");
            view.set(orientation, at, down).expect("turned down");
        }
    });
    world.command(&format!("/tp 16.5 {} 11.5", DECK as f64 + 1.5));
    world.run(2.0);
    world.look(90.0, -32.0);
    world.run(0.2);
    world.command("/ship sit");
    world.act(|server| {
        let ships: Vec<GridId> = server
            .data()
            .grids()
            .iter()
            .filter(|(_, grid)| grid.terrain.is_none())
            .map(|(id, _)| id)
            .collect();
        for ship in ships {
            let _ = server.set_grid_held(ship, false);
            let _ = server.set_grid_velocity(ship, [0.0, 25.0, 0.0], [0.0; 3]);
        }
    });
    world.run_holding(3.0, &[ShiftLeft]);
    world.run_looking(3.0, &[ShiftLeft, KeyW], 0.5, 0.0);
    world.run_looking(3.0, &[KeyA, KeyQ], -0.5, 0.1);
    world.run_holding(2.0, &[KeyD, KeyS, KeyE]);
    world.run_holding(2.0, &[ControlLeft]);
    world.press(KeyM);
    world.run(2.0);
    world.press(Tab);
    world.run(1.0);
    world.press(KeyM);
    world.press(KeyU);
    world.run(2.0);
    // A raft in the air, made a ship of by a command, held and let go.
    world.act(move |server| {
        let root = GridId::root(LevelIndex::MAIN);
        let mut view = server.grid(root).expect("the level");
        for x in 40..45 {
            for z in 20..25 {
                view.set(channel, VoxelCoordinate::new(x, DECK + 10, z), stone)
                    .expect("a block");
            }
        }
    });
    world.command("/fly");
    world.command(&format!("/tp 42.5 {} 22.5", DECK + 14));
    world.look(0.0, -89.0);
    world.command("/ship create");
    world.command("/ship hold on");
    world.run(1.0);
    world.command("/ship hold off");
    world.run(3.0);

    // Rafts and walls that fall on the ground and each other.
    world.act(move |server| {
        for (index, size) in [3_i128, 5, 4, 6].into_iter().enumerate() {
            let grid = server
                .create_grid(
                    LevelIndex::MAIN,
                    pose(
                        30.0 + index as f64 * 9.0,
                        (DECK - 10) as f64 + index as f64 * 7.0,
                        30.0,
                    ),
                )
                .expect("a ship");
            let mut view = server.grid(grid).expect("the ship");
            for x in 0..size {
                for y in 0..2 {
                    for z in 0..size {
                        let block = if (x + z) % 2 == 0 { stone } else { wood };
                        view.set(channel, VoxelCoordinate::new(x, y, z), block)
                            .expect("a block");
                    }
                }
            }
        }
    });
    world.command(&format!("/tp 40 {} 60", DECK - 15));
    world.look(0.0, -10.0);
    world.run(6.0);

    // Pairs of cars with joint ends of the three kinds, facing each other and weightless, to couple.
    let ends = [
        dev_ball_joint_id(),
        dev_hinge_joint_id(),
        dev_axle_joint_id(),
    ]
    .map(|id| blocks.raw_id_of(&id).expect("registered"));
    for (index, end) in ends.into_iter().enumerate() {
        let z = 80 + index as i128 * 12;
        world.act(move |server| {
            for (x, face, nose) in [
                (60_i128, FaceDirection::PositiveX, 4_i128),
                (66, FaceDirection::NegativeX, -1),
            ] {
                let grid = server
                    .create_grid(LevelIndex::MAIN, pose(x as f64, SPACE as f64, z as f64))
                    .expect("a car");
                let mut view = server.grid(grid).expect("the car");
                for along in 0..4 {
                    for across in 0..2 {
                        view.set(channel, VoxelCoordinate::new(along, 0, across), stone)
                            .expect("a block");
                    }
                }
                let at = VoxelCoordinate::new(nose, 0, 0);
                view.set(channel, at, end).expect("an end");
                view.set(
                    orientation,
                    at,
                    turn_carrying(FaceDirection::PositiveY, face).index().into(),
                )
                .expect("a turn");
            }
        });
    }
    world.command(&format!("/tp 63 {} 92", SPACE + 7));
    world.look(0.0, -35.0);
    world.run(8.0);
    world.command("/joint lock");
    world.command("/joint unlock");
    world.command("/joint immobilize");
    world.command("/joint mobilize");
    world.command("/joint decouple");
    world.run(3.0);
    // A ship over a planet at speed, far above everything.
    let seat_raw = blocks.raw_id_of(&dev_command_seat_id()).expect("seat");
    world.act(move |server| {
        let grid = server
            .create_grid(LevelIndex::MAIN, pose(0.0, 70_000.0, 0.0))
            .expect("a ship");
        server.set_grid_held(grid, true).expect("held");
        let mut view = server.grid(grid).expect("the ship");
        for x in 0..8 {
            for z in 0..8 {
                view.set(channel, VoxelCoordinate::new(x, 0, z), stone)
                    .expect("a block");
            }
        }
        view.set(channel, VoxelCoordinate::new(3, 1, 3), seat_raw)
            .expect("the seat");
    });
    world.command("/tp 4.5 70001.5 3.5");
    world.run(3.0);
    world.act(|server| {
        let far: Vec<GridId> = server
            .data()
            .grids()
            .iter()
            .filter(|(_, grid)| (2100..3000).contains(&grid.pose.position.brick().y()))
            .map(|(id, _)| id)
            .collect();
        for grid in far {
            let _ = server.set_grid_held(grid, false);
            let _ = server.set_grid_velocity(grid, [3000.0, 0.0, 0.0], [0.0, 0.05, 0.0]);
        }
    });
    world.run(8.0);
    world.look(0.0, -80.0);
    world.run(3.0);
    // What the notes of the demo suggest: build something on the ground, make a ship of it, let it go.
    world.command("/tp voxunami_cave:planet 90 0");
    world.run(2.0);
    world.look(0.0, -50.0);
    for _ in 0..5 {
        world.click(MouseButton::Secondary);
        world.run(0.5);
    }
    world.command("/ship create");
    world.command("/ship hold on");
    world.run(1.0);
    world.command("/ship hold off");
    world.run(3.0);
}

fn levels_light_and_fire() {
    use KeyCode::*;
    let mut world = at_the_spawn(8, 0.0, -40.0);
    world.command("/fly");
    let base = GROUND + 8;
    world.command(&format!("/tp 24 {} 18", base + 4));
    world.run(0.5);
    for (dx, dz) in [(0, 0), (2, 0), (-2, 0), (0, 2), (0, -2), (3, 3)] {
        request_block(
            &mut world.player.session,
            VoxelCoordinate::new(24 + dx, base, 16 + dz),
            "base_blocks:fire",
        );
    }
    for x in 20..29 {
        request_block(
            &mut world.player.session,
            VoxelCoordinate::new(x, base, 20),
            "base_blocks:wood",
        );
    }
    request_block(
        &mut world.player.session,
        VoxelCoordinate::new(20, base + 3, 18),
        "base_blocks:lamp",
    );
    world.run(0.5);
    world.command(&format!("/tp 24 {} 28", base + 9));
    world.run(8.0);
    world.command("/light multiscale");
    world.run(4.0);
    world.command("/light classic");
    world.command("/level list");
    world.command("/level go voxunami_cave:mini_cosmos");
    world.run_looking(5.0, &[KeyW, ControlLeft], 2.0, 0.1);
    world.command("/level go voxunami_cave:overworld");
    world.command("/gamemode survival");
    world.look(0.0, -60.0);
    for _ in 0..6 {
        world.click(MouseButton::Primary);
    }
    world.run_holding(3.0, &[KeyW]);
    world.command("/gamemode creative");
}

fn eels() {
    use KeyCode::*;
    let mut world = World::<Eels>::new(6, [0.5, 0.5, 0.5], 0.0, 0.0);
    world.run(4.0);
    for turn in 0..16 {
        let keys: &[KeyCode] = match turn % 5 {
            0 => &[KeyA],
            1 => &[KeyD, KeyW],
            2 => &[KeyS],
            3 => &[Space],
            _ => &[],
        };
        for key in keys {
            world.player.session.key_pressed(*key);
        }
        world.run_holding(0.8, keys);
    }
    world.run(4.0);
}

fn merge_2048() {
    use KeyCode::*;
    let mut world = World::<Game2048>::new(6, [8.0, 12.0, 24.0], 0.0, -20.0);
    for turn in 0..24 {
        world.look((turn * 37 % 360) as f64, -((10 + turn * 7 % 60) as f64));
        world.press([Digit1, Digit2, Digit3][turn % 3]);
        world.click(MouseButton::Primary);
        world.click(MouseButton::Secondary);
        if turn % 6 == 5 {
            world.run_holding(1.0, &[KeyW]);
        }
    }
}

/// A server on its own thread that others join over TCP, as a LAN game runs.
fn network() {
    use KeyCode::*;
    let content = CaveContent::new();
    let world = content.new_world(SEED);
    let mut settings = HostSettings::local(8);
    settings.network = Some(Box::new(listen_on("127.0.0.1:24897").expect("listens")));
    settings.announce_players = true;
    let host = ServerThread::<Cave>::start(content, world, settings).expect("the server starts");
    let mut players: Vec<Player<Cave>> = (1..=2_u8)
        .map(|who| {
            let connection: Box<dyn Connection> =
                Box::new(connect_to("127.0.0.1:24897").expect("connects"));
            Player::new(
                connection,
                8,
                Cave::default_camera().position,
                f64::from(who) * 40.0,
                -30.0,
                who,
                &mut || std::thread::sleep(Duration::from_millis(1)),
            )
        })
        .collect();
    for step in 0..900_u32 {
        for (index, player) in players.iter_mut().enumerate() {
            player.keys = if (step / 120 + index as u32).is_multiple_of(2) {
                [KeyW].into_iter().collect()
            } else {
                [KeyS, KeyD, Space].into_iter().collect()
            };
            player.session.camera.look_by(0.01, 0.0);
            if step % 97 == 0 {
                player.session.mouse_pressed(MouseButton::Secondary);
            }
            if step % 131 == 0 {
                player.session.mouse_pressed(MouseButton::Primary);
            }
            if step == 300 {
                player.session.send_chat("over here");
                player.session.send_command("/tp");
            }
            player.frame();
        }
    }
    for player in &mut players {
        player.session.say_goodbye();
    }
    let _ = host.stop();
}
