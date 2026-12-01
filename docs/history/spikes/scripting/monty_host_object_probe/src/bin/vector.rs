//! Throwaway probe for the scripting data review: can a position be a class with arithmetic? A class defined in the session
//! is tried, and then whether a host can make an instance of it and hand it in.

use monty::MontyRepl;
use monty_types::{
    CompileOptions, MontyObject, MontyUuid, PrintWriter, ResourceTracker,
    unstable::{MontyNode, child, node},
};

const VECTOR: &str = r#"
class Vector:
    def __init__(self, x, y, z):
        self.x, self.y, self.z = x, y, z
    def __add__(self, other):
        ox, oy, oz = other
        return Vector(self.x + ox, self.y + oy, self.z + oz)
    __radd__ = __add__
    def __sub__(self, other):
        ox, oy, oz = other
        return Vector(self.x - ox, self.y - oy, self.z - oz)
    def __mul__(self, k):
        return Vector(self.x * k, self.y * k, self.z * k)
    def __eq__(self, other):
        return tuple(self) == tuple(other)
    def __iter__(self):
        return iter((self.x, self.y, self.z))
    def __getitem__(self, i):
        return (self.x, self.y, self.z)[i]
    def __len__(self):
        return 3
    def __abs__(self):
        return (self.x * self.x + self.y * self.y + self.z * self.z) ** 0.5
    def __repr__(self):
        return f"Vector({self.x}, {self.y}, {self.z})"
a = Vector(1, 2, 3)
"#;

fn feed(repl: &mut MontyRepl, code: &str, inputs: Vec<(String, MontyObject)>) -> Result<MontyObject, String> {
    let mut printed = String::new();
    repl.feed_run(code, inputs, PrintWriter::CollectString(&mut printed, Some(4096)))
        .map_err(|error| error.to_string().lines().last().unwrap_or("").to_owned())
}

fn shown(result: Result<MontyObject, String>) -> String {
    match result {
        Ok(value) => value.py_repr(),
        Err(error) => format!("ERROR {error}"),
    }
}

fn session() -> MontyRepl {
    let mut repl = MontyRepl::new("v.py", ResourceTracker::default(), CompileOptions::default());
    feed(&mut repl, VECTOR, vec![]).expect("the class");
    repl
}

fn main() {
    println!("==== a class defined in the session");
    for code in [
        "a + (0, 0, 5)",
        "(0, 0, 5) + a",
        "a - a",
        "a * 2",
        "a == Vector(1, 2, 3)",
        "x, y, z = a\n(x, y, z)",
        "a[2]",
        "len(a)",
        "abs(a)",
        "tuple(a)",
        "str(a)",
        "{a: 1}",
        "dir(a)",
        "help(a)",
        "def f():\n    yield 1",
    ] {
        println!("{:30} => {}", format!("{code:?}"), shown(feed(&mut session(), code, vec![])));
    }

    println!("==== an instance of it made by the host");
    let mut repl = session();
    let sample = feed(&mut repl, "Vector(0, 0, 0)", vec![]).expect("an instance");
    let view = sample.as_ref();
    let MontyNode::ClassInstance { class_type, .. } = node(view) else {
        panic!("not an instance")
    };
    let MontyNode::ClassType(class) = node(child(view, *class_type)) else {
        panic!("not a class")
    };
    let class = MontyObject::class_type(class.name.clone(), class.id, false, false, []);
    let made = MontyObject::class_instance(
        class,
        MontyUuid::from_u128(77),
        [("x", 10), ("y", 20), ("z", 30)].map(|(name, value)| (MontyObject::string(name), MontyObject::int(value))),
    );
    let result = feed(&mut repl, "v + (1, 1, 1)", vec![("v".to_owned(), made)]);
    println!("{:30} => {}", "v + (1, 1, 1)", shown(result));
}
