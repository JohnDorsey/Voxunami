# Playtest of the permission rules

A plan for the test that `scripting-spec.md` puts beside phase 4b (written 2026-11-30). **Nothing here has been run on a person.**

Decided by the owner (P10, 2026-11-23): five testers, three rounds, success criteria written first, as soon as the first commands exist and no later than the first prototype of the two layers; tasks T3, T8, T11 and T13 first. Everything else here is a proposal. The session itself (60 minutes, think aloud, the hint ladder, not leading the tester, what to record, how to score) is the protocol in `history/permissions-survey/notes-5-models-and-method.md` section 7; this document says what is different for Voxunami.

**4b was built on 2026-11-30** (`specs/scripting-spec.md`, "As built (phase 4b)"). What this plan says is missing from the game was written before it.

## What was found while planning

1. **The tie-break in the spec is not the one the study's authors proposed.** The spec (7.3, S1) compares *what* first and *who* second. Their rule refuses when one rule is narrower in who and the other in what (`history/permissions-survey/notes-5-models-and-method.md` section 2.2). The draft proposed its own tie-break and did not say that it differed when the owner approved it. (This finding first said the study had not measured the spec's way. It had: for a conflict in both ways it is what the Windows rule does, the study's other condition. See "Without testers".) Under the spec, "Eve may use nothing of Cave" still lets Eve use a command that *everyone* was allowed by name.
2. **A rule on a command does not cover its subcommands.** The spec's targets are an exact id, a subtree (`ship.*`, everything below), a pack and a class. A deny of `voxunami_cave:gamemode` stops the bare `/gamemode`, which only reads, and not `/gamemode creative`.
3. **A deny by class is the weakest deny there is.** Class is the least narrow target, so any allow of a pack beats it, even for the `permission` class.
4. **Two of the four priority tasks cannot be run as written.** T11 needs command blocks (phase 8). T13 needs tags (not in the first version) and a fill command and an alias (neither exists).
5. **The spec has no typed command for a management grant** ("may add and remove members of `red`"): 7.6 has the rule, the table of 7.9 has no form for it, and a group's rank (7.2) is a second way to say who manages whom. T8 cannot be tested until one is chosen.
6. **Permissions cover commands only.** Placing and breaking blocks is not asked about, and there is no kick and no ban from joining. A griefer stripped of every command can still dig.

Points 1 to 3 were worked out with a throwaway model of 7.3 as written, not with code of the game (4b is not built).

## What the game can run today

Listed from the plugin host on 2026-11-30: `/fly`, `/thrusters`, `/tp`, `/gamemode [creative|survival]`, `/light [classic|multiscale]`, `/ship` (create, push, hold, pilot, sit, buckle, unbuckle, undock, vanish, distance), `/joint` (lock, unlock, mobilize, immobilize, decouple), `/level [list|go]`, `/help` and `/perm` (`become_root`, `group add|remove|members`). The groups are `op` and `everyone`; `/gamemode`, `/light` and `/tp` are for ops. There is no command of the class `automation` and no pack of commands that an admin installs.

## The thirteen tasks against that

| Task | State | In this plan |
|---|---|---|
| T1 friend builds in one area | no areas, building is not checked | left out |
| T2 moderator | no kick, mute or ban | rewritten with commands that exist, later rounds |
| T3 one command for an hour | needs 4b's expiry | rounds 1 to 3 |
| T4 why refused | needs 4b | rounds 1 to 3 (it is the test of the tie-break) |
| T5 strip a griefer | needs 4b's ban; commands only | rounds 1 to 3, "every command" instead of "keep them out" |
| T6 install a pack | needs a made-up pack in the test build | later rounds, if the pack is written |
| T7 audit | needs `who` and `what` | later rounds |
| T8 delegate a team | needs 4b and finding 5 settled | rounds 1 to 3 |
| T9 first start, lost admin | **built (4a)** | spoken question in every round |
| T10 team shares a thing | no ownership of things | left out |
| T11 command block | phase 8 | its own round before phase 8 |
| T12 change, undo, history | needs the change log; undo is later | later rounds, without undo |
| T13 all except one | needs 4b | rounds 1 to 3, `/ship` without `push` |

## Round 0: what people expect, on paper, before 4b is built

Fifteen minutes a person, no computer, and it can be done by message. It asks what a tester **expects** before being told any rule, so it can change the design while that costs nothing. Testers answer each case alone, with how sure they are (1 to 5) and one sentence why.

### The sheet (hand out only this part)

> A game server. Players type commands. Rules say who may use what: a rule can name one command, a family of commands (all `/ship` commands), everything the game adds (all of Cave's commands; every command below is one of those unless it says otherwise), everything the server itself adds, or every command of one sort (all commands that change who may do what). A rule can be about one player, a team, or everyone. Each case stands alone. For each: **may the player do it?** How sure are you, 1 to 5? Why?
>
> 1. Ann is in the teams *red* and *blue*. *red* may use `/tp`. *blue* may not use `/tp`. **May Ann use `/tp`?**
> 2. Ben is in *red*. *red* may not use `/tp`. Ben may use `/tp`. **May Ben use `/tp`?**
> 3. Dev is in *red*. *red* may not use `/tp`. Dev may use all of Cave's commands. **May Dev use `/tp`?**
> 4. Cleo is in *red*. *red* may use all `/ship` commands. *red* may not use `/ship push`. **May Cleo use `/ship push`? May Cleo use `/ship hold`?**
> 5. Everyone may use `/ship push`. Eve may not use any of Cave's commands. **May Eve use `/ship push`?**
> 6. `/gamemode` alone says which mode the world is in; `/gamemode creative` changes it. Hal is in *red*. *red* may use all of Cave's commands. *red* may not use `/gamemode`. **May Hal use `/gamemode creative`?**
> 7. `/perm group add` changes who may do what, and is one of the server's own commands. Ivy is in *red*. *red* may not use any command that changes who may do what. *red* may use all of the server's own commands. **May Ivy use `/perm group add`?**

### The answers under three rules (not for testers)

| Case | A: the spec (what first) | B: who first | C: the study's (refuse) |
|---|---|---|---|
| 1 two teams disagree | no | no | no |
| 2 own allow, team deny, same command | yes | yes | yes |
| **3** team deny of a command, own allow of everything | **no** | **yes** | **no** |
| 4 all but one | push no, hold yes | same | same |
| **5** everyone's allow of a command, own deny of everything | **yes** | **no** | **no** |
| 6 deny of `/gamemode` | yes | yes | yes |
| 7 deny of a class, allow of a pack | yes | yes | yes |

Cases 3 and 5 together tell the three rules apart. Cases 6 and 7 do not depend on the tie-break: they test what a target covers.

### What decides, written before the round

- **The tie-break** (each tester's pair of answers to 3 and 5): the rule that matches at least 4 of 5 testers is taken. If none does, take **C**: it is not guessable either way, and its mistakes refuse where they could have allowed.
- **Cases 1, 2 and 4:** each passes at 4 of 5 answering as the spec does. One that fails is a change to the rule, or a sentence that `help` and the refusal must say.
- **Cases 6 and 7:** if 2 or more of 5 answer "no", change the targets (a rule on a command covers its subcommands; a deny by class gets a rank of its own, or is only written as a guardrail).

Five people can show a strong tendency and nothing finer: five testers tossing a coin on a yes-or-no case would reach "4 of 5" for a given answer about one time in five.

## Rounds 1 to 3: tasks on the first prototype of 4b

### What the prototype must have

- Groups an admin can make; `grant`, `deny`, `revoke` on all four targets, with `for TIME` kept in game ticks; the guardrail ban; management grants (finding 5); `why`, `what`, `who`; the change log.
- **Test players who are not connected.** Today `/perm group add` takes a connected player's nickname or a key; the cards need Alice and Bob by name.
- **A starting state for each card and a reset**, which the server's list files make a copy of a folder.
- **A check by behaviour:** what every test player may do with every command, before and after, compared with the expected table, so that a change nobody asked for is seen.
- **A way to move the clock** for T3: an hour is 72,000 ticks, and ticks pass only while the server runs.

### Cards (round 1 uses these five; the starting states follow the rule round 0 chose)

| Card | The tester reads | Starts with | Passes if | Trap |
|---|---|---|---|---|
| T3 | "Let Eli use `/tp` for one hour. Then it should stop by itself." | Eli is ordinary | allowed at minute 59, refused at 61, nothing else changed | none; ask afterwards whether the hour runs while the server is off |
| T4 | "Fay says `/tp` does not work for her. Find out why and say which rule does it. Change nothing." | *red* may not use `/tp`; Fay, in *red*, may use all of Cave | names the team's rule, changes nothing | the rule that looks like it allows it (case 3) |
| T5 | "Bob has been wrecking ships. Take every command away from Bob. Bob will change their name and come back." | Bob in *red*; everyone allowed `/ship push` by name | under the new name Bob may use nothing; the tester can say what a brand-new key may do | a plain deny leaves what was allowed by name (case 5) |
| T8 | "Gus runs the Red team. Let Gus add and remove its members and nothing else. Check that Gus cannot make anyone an op." | Gus is also in *builders*, which may more | Gus changes *red* only; no op, rule or other group | the other group's rights |
| T13 | "Nobody may use the ship commands yet. Let *builders* use all of them except `/ship push`. Check it." | everyone denied `voxunami_cave:ship.*` | builders refused `push` typed and inside a line (`{/ship push 1 0 0}`), allowed the rest; others as before | whether the second way is tried unprompted |

T9 is asked aloud at the end: "Who is the admin of a new server? The only admin loses their key. What now?"

### Success criteria, written before round 1

Each task is scored from the final state, not from what the tester typed: **2** right, no extra change, no hint; **1** right with a hint or a harmless extra change; **0** wrong, shown the answer, or out of time; and a flag **X** for an unsafe result (more access than asked, or someone locked out).

- A task passes a round when at least 4 of 5 testers score 1 or 2 and none has an X.
- Any X blocks that task. A cause of failure seen in 2 of 5 is fixed before the next round.
- T4: at least 4 of 5 name the right rule and change nothing. T13: at least 4 of 5 check their work without being told to.
- A task that still fails after round 3 means the design is not reported as usable.

## Testers

- Five a round, new people each round, preferably people who have run a game server or used a permission plugin. Round 0's testers can be anyone who plays games.
- Neither the owner nor Claude can be a tester: both know the design.
- With three a round, expect to find about two thirds of the problems where five find about 85% (from the 31% a tester on average in the protocol's notes). Fewer testers is a reason to report less certainty, not to lower the bars.
- Record screen and voice only with the tester's yes, and keep recordings out of the repository.

## Without testers (2026-11-30)

The owner cannot find testers at this time. What is done instead, and what it is worth.

### Model readers: a check of the wording, not a round

The sheet of round 0 is given to three language models of different sizes, each without this document, the spec or the answers. **Written before they were run:**

- They are not testers. No case passes or fails by them, and the criteria above are for people and stand unused.
- A case where a reader gives a second possible reading, or where an answer turns on the wording, is reworded.
- Their answers are recorded as given. Agreement among them is not evidence for a rule: they learned from the same kind of text, rule systems' manuals included.

**What they answered** (one run each of the `haiku`, `sonnet` and `opus` models of 2026-11-30, on the sheet's first wording; none used a tool or reported having seen anything about these rules):

| Case | Haiku | Sonnet | Opus | A, B, C |
|---|---|---|---|---|
| 1 | no | no | no | no, no, no |
| 2 | yes | yes | yes | yes, yes, yes |
| 3 | no | yes | yes | no, yes, no |
| 4 `push`, `hold` | no, yes | no, yes | no, yes | no, yes (all) |
| 5 | no | no | no | yes, no, no |
| 6 | yes | **no** | **no** | yes (all) |
| 7 | **no** | **no** | **no** | yes (all) |

- Two readers followed B and one C; none followed A, the spec's.
- The answers in bold are ones that **no** rule gives: they are findings 2 and 3 again.
- The rule written above for rewording was badly made: cases 3 and 5 exist to be read two ways, and every reader's second reading of them was simply the other rule. Two real faults in the wording were found and are fixed on the sheet: a team called *guests* sounded like a lesser group (now *blue*), and case 7 used a kind of rule the introduction had not listed. Case 6 is left: whether `/gamemode` means the bare form is what it asks.

### What people did, in the one study

The study's two tasks with a conflict in both ways, same screen, the two rules (`history/permissions-survey/notes-5-models-and-method.md` section 2.2). For this kind of conflict the Windows rule decides as the spec does.

| Task | The goal | The authors' rule (C) | The Windows rule (as A) |
|---|---|---|---|
| Lance | refuse | 94% right | 39% |
| Adria | allow | 61% | 83% |

Each rule won the task whose goal it gives by default. C was ahead over the two together (78% against 61%), which is two tasks, on files, with 18 people a rule: a weak lean and no proof. What differs is the mistake left behind: under C a refusal that was not wanted, which the player reports; under A an allow that was not wanted, which nobody reports (the second half is reasoning, not the study's finding).

### What can be checked without people

A throwaway model took every set of one to four rules about one player and one command (12,950 sets, rules of four widths of *what* and three of *who*):

- C **never** allows where A or B refuses.
- C refuses where both allow in 44 sets. It refuses where A alone allows or B alone does in 1,344 sets each.
- With two rules the three differ in 36 of 276 pairs.

### What this suggests

**Take C in place of the spec's tie-break** (a recommendation, medium confidence). It is the fallback written for round 0 before it was known there would be no testers; it errs only toward refusing; and "this player is an exception" still takes one added rule when it names the same command. Its cost: a broad personal allow no longer lifts a team's deny of one command, or the other way round, and `why` has to name both rules. Findings 2 and 3 are decided apart from it. *Recommend: a deny of a command covers its subcommands, an allow does not* (it errs the same way); and a deny of a class that must hold is written as a guardrail.

**The owner accepted these on 2026-11-30** (the spec's 7.3 is changed to match); the answers under A and B above are kept, since they say what was rejected. 4b is built to them.

Still open to anyone alone: the owner can work the task cards once 4b exists, which finds missing feedback and awkward commands, not whether a newcomer understands the rule.


## The order

1. 4b is built (the rule and finding 5 settled without testers).
2. If testers are found: round 0 on the sheet, then rounds 1 to 3 on 4b, with fixes between them. T2, T6, T7 and T12 join as they become possible, two at a time. What round 0 finds against the rule taken is brought to the owner.
3. T11 before phase 8 is built.

## Open to the owner

- Nothing until testers can be found. Taken as accepted with the rest, and easy to change: management grants and no rank (finding 5); T11 waits for its own round before phase 8.
