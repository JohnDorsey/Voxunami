//! What the server does with code of several lines, as the script box sends it.

use super::script_commands::{calling, said};
use super::script_function_marks::command;

#[test]
fn a_script_of_several_lines_runs_whole_and_says_which_line_failed() {
    let (mut rig, mut root, _second) = calling();
    let sum = [
        ">",
        "# add them up (it's {.not} a hole)",
        "total = 0",
        "for n in [1, 2, 3]:",
        "    total += n",
        "",
        "print(total)",
        "total * 2",
    ]
    .join("\n");
    assert_eq!(said(&mut rig, &mut root, &sum), ["6", "12"]);
    assert_eq!(
        said(&mut rig, &mut root, ">x = 1\n\ny = x / 0"),
        ["line 3: ZeroDivisionError: division by zero"]
    );
    assert_eq!(
        said(&mut rig, &mut root, ">\n\n1 / 0"),
        ["line 3: ZeroDivisionError: division by zero"],
        "empty lines at the start count, as the box numbers them"
    );
    assert_eq!(
        said(&mut rig, &mut root, ">a = 1\nif a:\nb = 2"),
        ["line 3: SyntaxError: Expected an indented block after `if` statement"]
    );
    // a line alone is not numbered
    assert_eq!(
        said(&mut rig, &mut root, ">1 / 0"),
        ["ZeroDivisionError: division by zero"]
    );
}

#[test]
fn a_script_longer_than_a_command_may_be_is_run() {
    let (mut rig, mut root, _second) = calling();
    let code = format!(">n = 0\n{}n", "n += 1\n".repeat(600));
    assert!(code.len() > 4000);
    assert_eq!(said(&mut rig, &mut root, &code), ["600"]);
}

#[test]
fn a_function_written_over_several_lines_is_shared_and_called_with_its_comments() {
    let (mut rig, mut root, mut second) = calling();
    let defined = [
        ">def tally(*numbers):",
        "    # don't count what isn't there",
        "    total = 0",
        "    for number in numbers:",
        "        total += number",
        "    return total",
    ]
    .join("\n");
    assert!(said(&mut rig, &mut root, &defined).is_empty());
    let create = ">t = server.shared_functions.create('tally')";
    assert!(said(&mut rig, &mut root, create).is_empty());
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call tally",
    );
    let call = ">server.shared_functions.get_by_name('tally')(1, 2, 3)";
    assert_eq!(said(&mut rig, &mut second, call), ["6"]);
    let source = said(
        &mut rig,
        &mut root,
        ">print(server.shared_functions.get_by_name('tally').get_source())",
    );
    assert_eq!(source.len(), 6, "{source:?}");
    assert_eq!(source[1], "    # don't count what isn't there");
}
