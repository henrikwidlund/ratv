//! Checks that the waits of the tests for something that must come use
//! `WAIT_LIMIT`. Each other limit in a `timeout(`, `timeout_at(` or
//! `wait_within(` call in test code has an [`OWN_LIMIT`] comment with a
//! reason: on the line of the call, or in the comment lines right above it,
//! with no other line between them. Reasons are for example a wait for
//! something that must not come, a limit that the test checks, a limit of a
//! fake, the limit of a caller, a longer wait for something that must come
//! (as `DRAIN`), a single poll with `Duration::ZERO`, or an outer limit
//! above a limit of the client. A deadline in `timeout_at(` always needs the
//! comment.
//!
//! Test code is each file in `tests`, and in each file in `src`: each item
//! with a `#[cfg(..)]` that has the name `test`, as a test `mod`, a `fn` or a
//! `const`, see [`test_lines`]. A `mod` in test code in `src` whose code is in
//! another file, as `mod tests;`, makes that file test code too. If that file
//! is not in `src`, the check fails, because it cannot check the file.
//!
//! The check reads the code as text, so it has limits. Not known: a limit in
//! a variable named `WAIT_LIMIT` that is not the shared one, a limit given to
//! another helper or as an option, strings over lines, raw strings, block
//! comments, a `'"'`, `'{'`, `'}'`, `'('` or `')'` char, a `cfg` or a `mod`
//! declaration over lines, and the `mod` declarations of the files in
//! `tests`. A call name inside a string on one line counts as a call.
//!
//! Also checks that test code does not wait without a limit in the forms of
//! [`WAITS`]: such a wait is inside the brackets of a `timeout(`,
//! `timeout_at(` or `wait_within(` call, or it has a [`NO_LIMIT`] comment
//! with a reason: on the line of the wait call (for a call chain over
//! lines, the line with the name of [`WAITS`]), or in the comment lines right
//! above that line. Not seen: a wait that is stored first and awaited later,
//! a wait in a `select!` arm, and other calls that wait, as a task handle
//! (`JoinHandle`) or a read call (`read_to_end`). If the brackets of
//! a call with a limit do not close in a file, the check fails for that file.
//!
//! Also checks that `WAIT_LIMIT` of the unit tests in `src/lib.rs` and of the
//! fakes in `tests/support/watched.rs` are the same.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The label of a limit that is not `WAIT_LIMIT`. A reason must follow it.
const OWN_LIMIT: &str = "// Own limit:";

/// The label of a wait that has no time limit on purpose. A reason must
/// follow it.
const NO_LIMIT: &str = "// No limit:";

/// Calls that wait for a value from the client or a fake when `.await`
/// follows them. `(` means that arguments follow.
const WAITS: [&str; 6] = [
    ".recv()",
    ".changed()",
    ".wait_for(",
    ".closed()",
    ".closed_protocol()",
    ".until(",
];

/// Calls that take a time limit or a deadline as their first argument. A
/// call must start a name: the char before it is not part of a name, or
/// white space comes between them.
const TAKERS: [&str; 3] = ["timeout(", "timeout_at(", "wait_within("];

/// What a file is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Library code: only its test code is checked, see [`test_lines`].
    Code,
    /// A test file: the whole file is checked.
    Test,
}

/// Calls `f` with the byte index of each char of `line` that is not inside a
/// string, until `f` returns false. The quotes of a string are given.
fn for_code_chars(line: &str, mut f: impl FnMut(usize, char) -> bool) {
    let (mut in_string, mut escaped) = (false, false);
    for (i, c) in line.char_indices() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            if in_string {
                continue;
            }
        } else if c == '"' {
            in_string = true;
        }
        if !f(i, c) {
            return;
        }
    }
}

/// The part of `line` before a `//` comment. A `//` in a string, as in a
/// URL, is code.
fn code(line: &str) -> &str {
    let (mut end, mut slash) = (line.len(), false);
    for_code_chars(line, |i, c| {
        if c == '/' && slash {
            end = i - 1;
            return false;
        }
        slash = c == '/';
        true
    });
    &line[..end]
}

/// Whether `c` can be part of a name.
fn is_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `line` is a `#[cfg(` line with the name `test`, as
/// `#[cfg(test)]` or `#[cfg(all(test, unix))]`.
fn is_test_cfg(line: &str) -> bool {
    let line = code(line).trim();
    line.starts_with("#[cfg(") && line.split(|c| !is_name(c)).any(|name| name == "test")
}

/// The index of the last line of the item that starts with its attributes
/// at line `first`: the line where a `}` closes the last open bracket, or
/// where a `;` comes outside brackets. The last line if neither comes.
fn item_end(lines: &[&str], first: usize) -> usize {
    let mut depth = 0_usize;
    for (i, line) in lines.iter().enumerate().skip(first) {
        let mut end = false;
        for_code_chars(code(line), |_, c| {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                '}' => {
                    depth = depth.saturating_sub(1);
                    end = depth == 0;
                }
                ';' => end = depth == 0,
                _ => {}
            }
            !end
        });
        if end {
            return i;
        }
    }
    lines.len() - 1
}

/// For each line of a file, whether it is test code. In a test file, each
/// line is. In library code, the lines of each item with a [`is_test_cfg`]
/// attribute are, see [`item_end`].
fn test_lines(lines: &[&str], kind: Kind) -> Vec<bool> {
    let mut test = vec![kind == Kind::Test; lines.len()];
    if kind == Kind::Code {
        let mut i = 0;
        while i < lines.len() {
            if is_test_cfg(lines[i]) {
                let end = item_end(lines, i);
                test[i..=end].fill(true);
                i = end;
            }
            i += 1;
        }
    }
    test
}

/// The length of the attribute at the start of `text`, up to its `]`.
fn attribute_len(text: &str) -> Option<usize> {
    if !text.starts_with("#[") {
        return None;
    }
    let (mut depth, mut len) = (0_usize, None);
    for_code_chars(text, |i, c| {
        match c {
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    len = Some(i + 1);
                }
            }
            _ => {}
        }
        len.is_none()
    });
    len
}

/// The file in `#[path = "<file>"]` if `attribute` is such an attribute.
fn path_attribute(attribute: &str) -> Option<&str> {
    let rest = attribute.strip_prefix("#[")?.trim_start();
    let rest = rest.strip_prefix("path")?.trim_start().strip_prefix('=')?;
    rest.trim_start().strip_prefix('"')?.split('"').next()
}

/// The name of the `mod` that `item` declares without a body, as
/// `mod tests;` or `pub(crate) mod tests;`.
fn mod_declaration(item: &str) -> Option<&str> {
    let item = match item.strip_prefix("pub") {
        Some(rest) if rest.starts_with('(') => &rest[rest.find(')')? + 1..],
        Some(rest) if rest.starts_with(char::is_whitespace) => rest,
        _ => item,
    };
    let rest = item.trim_start().strip_prefix("mod")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    let (name, rest) = rest.split_at(rest.find(|c| !is_name(c)).unwrap_or(rest.len()));
    (!name.is_empty() && rest.trim() == ";").then_some(name)
}

/// A `mod` in test code whose code is in another file.
#[derive(Debug, PartialEq, Eq)]
struct OutOfLine {
    /// The index of its line.
    line: usize,
    name: String,
    /// The file of its `#[path]` attribute.
    path: Option<String>,
}

/// The `mod`s in the test code of `lines` whose code is in another file. An
/// attribute counts on the line of the `mod`, or on the attribute lines
/// right above it.
fn out_of_line_mods(lines: &[&str], test: &[bool]) -> Vec<OutOfLine> {
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate().filter(|&(i, _)| test[i]) {
        let mut item = code(line).trim();
        let mut path = None;
        while let Some(len) = attribute_len(item) {
            path = path.or_else(|| path_attribute(&item[..len]));
            item = item[len..].trim_start();
        }
        let Some(name) = mod_declaration(item) else {
            continue;
        };
        let above = lines[..i].iter().rev().map(|l| code(l).trim());
        for attribute in above.take_while(|l| l.starts_with("#[")) {
            path = path.or_else(|| path_attribute(attribute));
        }
        found.push(OutOfLine {
            line: i,
            name: name.to_owned(),
            path: path.map(str::to_owned),
        });
    }
    found
}

/// The files where the code of `module` can be, which `file` declares.
fn mod_files(file: &Path, module: &OutOfLine) -> Vec<PathBuf> {
    let dir = file.parent().expect("a folder");
    if let Some(path) = &module.path {
        return vec![dir.join(path)];
    }
    let name = file.file_name().and_then(OsStr::to_str);
    let dir = if matches!(name, Some("lib.rs" | "main.rs" | "mod.rs")) {
        dir.to_path_buf()
    } else {
        dir.join(file.file_stem().expect("a file name"))
    };
    vec![
        dir.join(format!("{}.rs", module.name)),
        dir.join(&module.name).join("mod.rs"),
    ]
}

/// Whether `label` with a reason starts a comment on `line`, or on one of
/// the comment lines right above it, with no other line between them.
fn labeled(lines: &[&str], line: usize, label: &str) -> bool {
    let label = |l: &str| {
        l[code(l).len()..]
            .strip_prefix(label)
            .is_some_and(|reason| !reason.trim().is_empty())
    };
    let comment = |l: &&&str| code(l).trim().is_empty() && !l.trim().is_empty();
    label(lines[line])
        || lines[..line]
            .iter()
            .rev()
            .take_while(comment)
            .any(|l| label(l))
}

/// The limits in the test code of `text` that are not `WAIT_LIMIT` and have
/// no [`OWN_LIMIT`] label, as `line: text`.
fn limit_hits(text: &str, kind: Kind) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let in_test = test_lines(&lines, kind);
    // The code without comments and white space, so that a call over lines
    // is found too. For each byte: its line, and whether white space comes
    // before its char.
    let mut squeezed = String::with_capacity(text.len());
    let mut bytes = Vec::with_capacity(text.len());
    for (i, line) in lines.iter().enumerate().filter(|&(i, _)| in_test[i]) {
        let mut gap = true;
        for c in code(line).chars() {
            if c.is_whitespace() {
                gap = true;
            } else {
                squeezed.push(c);
                bytes.extend(std::iter::repeat_n((i, gap), c.len_utf8()));
                gap = false;
            }
        }
    }
    let mut found = Vec::new();
    for taker in TAKERS {
        for (pos, _) in squeezed.match_indices(taker) {
            let (line, gap) = bytes[pos];
            let before = &squeezed[..pos];
            if !gap && before.chars().next_back().is_some_and(is_name) {
                continue;
            }
            // A definition is no call.
            if gap && before.ends_with("fn") && bytes[pos - 2].1 {
                continue;
            }
            let rest = &squeezed[pos + taker.len()..];
            let limit = rest.find([',', ')']).map_or(rest, |end| &rest[..end]);
            let shared = limit == "WAIT_LIMIT" || limit.ends_with("::WAIT_LIMIT");
            if !shared && !labeled(&lines, line, OWN_LIMIT) {
                found.push(format!("{}: {}", line + 1, lines[line].trim()));
            }
        }
    }
    found
}

/// Whether a taker call ends at byte `pos` of `text`, where its `(` is. See
/// [`TAKERS`]. White space is not in `text`, so `mytimeout(` and
/// `my timeout(` look the same here: both count as no call.
fn taker_ends_at(text: &str, pos: usize) -> bool {
    TAKERS.iter().any(|taker| {
        text[..=pos]
            .strip_suffix(taker)
            .is_some_and(|before| !before.chars().next_back().is_some_and(is_name))
    })
}

/// The length of the wait that starts `text`, with its `.await`. See
/// [`WAITS`].
fn wait_len(text: &str) -> Option<usize> {
    let wait = WAITS.iter().find(|w| text.starts_with(**w))?;
    let mut len = wait.len();
    if wait.ends_with('(') {
        // The end of the arguments.
        let mut depth = 1_usize;
        for (i, c) in text[len..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                len += i + 1;
                break;
            }
        }
        if depth > 0 {
            return None;
        }
    }
    let rest = text[len..].strip_prefix(".await")?;
    (!rest.starts_with(is_name)).then_some(len + ".await".len())
}

/// The waits of [`WAITS`] in the test code of `text` that are not inside the
/// brackets of a [`TAKERS`] call and have no [`NO_LIMIT`] label, as
/// `line: text`. The line is the line of the wait call. Text inside strings
/// is not read. A [`TAKERS`] call whose brackets do not close is a hit too,
/// because the waits after it cannot be checked.
fn bare_wait_hits(text: &str, kind: Kind) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let in_test = test_lines(&lines, kind);
    // The code without comments, strings and white space, and the line of
    // each byte.
    let mut squeezed = String::with_capacity(text.len());
    let mut line_of = Vec::with_capacity(text.len());
    for (i, line) in lines.iter().enumerate().filter(|&(i, _)| in_test[i]) {
        for_code_chars(code(line), |_, c| {
            if !c.is_whitespace() {
                squeezed.push(c);
                line_of.extend(std::iter::repeat_n(i, c.len_utf8()));
            }
            true
        });
    }
    let mut found = Vec::new();
    // For each open `(`: the line of the taker call that opened it.
    let mut open: Vec<Option<usize>> = Vec::new();
    for (pos, c) in squeezed.char_indices() {
        match c {
            '(' => open.push(taker_ends_at(&squeezed, pos).then(|| line_of[pos])),
            ')' => {
                open.pop();
            }
            '.' if wait_len(&squeezed[pos..]).is_some() => {
                let line = line_of[pos];
                if open.iter().all(Option::is_none) && !labeled(&lines, line, NO_LIMIT) {
                    found.push(format!("{}: {}", line + 1, lines[line].trim()));
                }
            }
            _ => {}
        }
    }
    if let Some(line) = open.into_iter().flatten().next() {
        found.push(format!(
            "{}: the brackets of this call do not close, so the scan cannot check the file",
            line + 1
        ));
    }
    found
}

/// Adds each `.rs` file in `dir` and its folders to `files`, except this
/// file.
fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read the folder") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            collect(&path, files);
        } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with(file!()) {
            files.push(path);
        }
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).expect("read the file")
}

/// The files in `src` that only hold test code, as each file of a `mod` in
/// test code is. Adds a hit to `found` for each such `mod` whose file is not
/// in `src`.
fn test_files_in_src(src: &[PathBuf], found: &mut Vec<String>) -> BTreeSet<PathBuf> {
    let mut test_files = BTreeSet::new();
    let mut todo: Vec<(PathBuf, Kind)> = src.iter().map(|p| (p.clone(), Kind::Code)).collect();
    while let Some((path, kind)) = todo.pop() {
        let text = read(&path);
        let lines: Vec<&str> = text.lines().collect();
        for module in out_of_line_mods(&lines, &test_lines(&lines, kind)) {
            let files = mod_files(&path, &module);
            match files.into_iter().find(|f| src.contains(f)) {
                Some(file) => {
                    if test_files.insert(file.clone()) {
                        todo.push((file, Kind::Test));
                    }
                }
                None => found.push(format!(
                    "{}:{}: the file of the test `mod {}` is not in `src`, so it is not checked",
                    path.display(),
                    module.line + 1,
                    module.name
                )),
            }
        }
    }
    test_files
}

#[test]
fn waits_use_the_wait_limit() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (mut src, mut tests) = (Vec::new(), Vec::new());
    collect(&root.join("src"), &mut src);
    collect(&root.join("tests"), &mut tests);
    let (mut found, mut bare) = (Vec::new(), Vec::new());
    let test_in_src = test_files_in_src(&src, &mut found);
    let files = src.iter().map(|p| {
        let kind = if test_in_src.contains(p) {
            Kind::Test
        } else {
            Kind::Code
        };
        (p, kind)
    });
    for (path, kind) in files.chain(tests.iter().map(|p| (p, Kind::Test))) {
        let text = read(path);
        for hit in limit_hits(&text, kind) {
            found.push(format!("{}:{hit}", path.display()));
        }
        for hit in bare_wait_hits(&text, kind) {
            bare.push(format!("{}:{hit}", path.display()));
        }
    }
    assert!(
        found.is_empty(),
        "time limits in test code: a wait for something that must come uses \
         WAIT_LIMIT. Any other limit gets `{OWN_LIMIT} <reason>` on its line or \
         in the comment lines right above it:\n{}",
        found.join("\n")
    );
    assert!(
        bare.is_empty(),
        "waits without a time limit in test code: put the wait inside \
         `timeout(WAIT_LIMIT, ..)`. A wait that needs no limit gets \
         `{NO_LIMIT} <reason>` on its line or in the comment lines right above \
         it:\n{}",
        bare.join("\n")
    );
}

#[test]
fn bare_waits_are_found_in_each_form() {
    let count = |text: &str| bare_wait_hits(text, Kind::Test).len();
    // Each form, also over lines. The line is the line of the wait call.
    assert_eq!(
        bare_wait_hits("let e = events.recv().await.unwrap();", Kind::Test),
        ["1: let e = events.recv().await.unwrap();".to_owned()]
    );
    assert_eq!(count("rx.changed().await.unwrap();"), 1);
    assert_eq!(count("assert!(client.closed().await.is_none());"), 1);
    assert_eq!(count("tv.closed_protocol().await;"), 1);
    assert_eq!(count("log.until(|l| l.done).await;"), 1);
    assert_eq!(count("timeout(limit, self.until(done)).await"), 0);
    assert_eq!(count("sleep_until(at).await;"), 0);
    assert_eq!(count("timeout(WAIT_LIMIT, client.closed()).await"), 0);
    assert_eq!(
        count("np.wait_for(|n| n.title.is_some()).await.unwrap();"),
        1
    );
    assert_eq!(
        bare_wait_hits(
            "while !messages\n    .recv()\n    .await\n    .unwrap()\n{}",
            Kind::Test
        ),
        ["2: .recv()".to_owned()]
    );
    assert_eq!(
        bare_wait_hits(
            "now_playing\n    .wait_for(|n| f(n))\n    .await",
            Kind::Test
        ),
        ["2: .wait_for(|n| f(n))".to_owned()]
    );
    // Inside the brackets of a call with a limit, also in a block there.
    assert_eq!(count("timeout(WAIT_LIMIT, events.recv()).await"), 0);
    assert_eq!(
        count("tokio::time::timeout(D, async { rx.recv().await }).await"),
        0
    );
    assert_eq!(count("timeout_at(end, rx.changed()).await"), 0);
    assert_eq!(
        count("log.wait_within(D, |l| l.x).await; rx.recv().await;"),
        1
    );
    assert_eq!(
        count("timeout(WAIT_LIMIT, async {\n    loop {\n        rx.recv().await;\n    }\n})"),
        0
    );
    // After the brackets close, and in the brackets of another call.
    assert_eq!(count("timeout(WAIT_LIMIT, f).await; rx.recv().await;"), 1);
    assert_eq!(count("assert_eq!(rx.recv().await.unwrap(), 1);"), 1);
    assert_eq!(count("my_timeout(D, rx.recv().await)"), 1);
    // A block that a call with a limit runs later is not seen as limited.
    assert_eq!(
        count("let f = async { rx.recv().await };\ntimeout(WAIT_LIMIT, f).await"),
        1
    );
    // Not awaited at the call, other names, comments and strings.
    assert_eq!(
        count("let wait = np.wait_for(|n| n.x); timeout(WAIT_LIMIT, wait).await"),
        0
    );
    assert_eq!(count("socket.recv_from(&mut buf).await"), 0);
    assert_eq!(count("rx.try_recv()"), 0);
    assert_eq!(count("rx.recv().awaits"), 0);
    assert_eq!(count("// rx.recv().await"), 0);
    assert_eq!(count("let s = \"rx.recv().await\";"), 0);
    // A bracket in a string is not read.
    assert_eq!(count("timeout(WAIT_LIMIT, f(\"))\", rx.recv().await))"), 0);
    // A label needs a reason. It counts on the line of the wait call, and
    // in the comment lines right above it.
    assert_eq!(
        count("// No limit: the fake ends with the test.\nrx.recv().await;"),
        0
    );
    assert_eq!(count("rx.recv().await; // No limit: a fake."), 0);
    assert_eq!(count("// No limit:\nrx.recv().await;"), 1);
    assert_eq!(count("// Own limit: a.\nrx.recv().await;"), 1);
    // The brackets of a call with a limit that do not close, here after a
    // string over lines.
    assert_eq!(
        bare_wait_hits(
            "timeout(WAIT_LIMIT, g(\"a\n\"));\nrx.recv().await;",
            Kind::Test
        ),
        [
            "1: the brackets of this call do not close, so the scan cannot check the file"
                .to_owned()
        ]
    );
    // Other brackets that do not close hide no wait.
    assert_eq!(count("f(x;\nrx.recv().await;"), 1);
    // In library code, only test code counts.
    let text = "async fn f() { rx.recv().await; }\n#[cfg(test)]\nmod tests {\n    \
                rx.changed().await;\n}\n";
    assert_eq!(
        bare_wait_hits(text, Kind::Code),
        ["4: rx.changed().await;".to_owned()]
    );
}

/// The value in `Duration::from_secs(..)` of the `const WAIT_LIMIT` line of
/// `text`.
fn wait_limit_secs(text: &str) -> Option<&str> {
    const SECS: &str = "Duration::from_secs(";
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with("const WAIT_LIMIT:"))?;
    let rest = &line[line.find(SECS)? + SECS.len()..];
    rest.split(')').next()
}

#[test]
fn wait_limits_are_the_same() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let secs = |path: &str| {
        wait_limit_secs(&read(&root.join(path)))
            .unwrap_or_else(|| panic!("no `const WAIT_LIMIT` with seconds in {path}"))
            .to_owned()
    };
    assert_eq!(
        secs("src/lib.rs"),
        secs("tests/support/watched.rs"),
        "WAIT_LIMIT of the unit tests and of the integration tests"
    );
}

#[test]
fn limit_hits_are_found_in_each_form() {
    let count = |text: &str| limit_hits(text, Kind::Test).len();
    let code_hits = |text: &str| limit_hits(text, Kind::Code);
    // Over lines, and with a label for the second one.
    let text = "let w = tokio::time::timeout(\n    Duration::from_secs(1),\n    f,\n);\n\
                // Own limit: checked.\nlet v = timeout(D, f);\n";
    assert_eq!(
        limit_hits(text, Kind::Test),
        ["1: let w = tokio::time::timeout(".to_owned()]
    );
    // The shared limit, also with a path.
    assert_eq!(count("timeout(WAIT_LIMIT, f)"), 0);
    assert_eq!(count("timeout(crate::WAIT_LIMIT, f)"), 0);
    assert_eq!(count("log.wait_within(mrp::WAIT_LIMIT, |l| l.x)"), 0);
    // Only the whole argument.
    assert_eq!(count("timeout(WAIT_LIMIT / 2, f)"), 1);
    assert_eq!(count("timeout(WAIT_LIMIT_2, f)"), 1);
    assert_eq!(count("log.wait_within(DRAIN, |l| l.x)"), 1);
    // Names that end with a taker, a definition and comments are no calls.
    assert_eq!(count("async fn request_timeout() {}"), 0);
    assert_eq!(count("async fn wait_within(&self, limit: Duration) {}"), 0);
    assert_eq!(count("// a timeout(D, f) in a comment"), 0);
    // A `//` in a string is code.
    assert_eq!(count("let u = \"http://a\"; timeout(D, f);"), 1);
    // A label needs a reason. It counts on the line of the call, and in the
    // comment lines right above it.
    assert_eq!(count("// Own limit:\ntimeout(D, f)"), 1);
    assert_eq!(count("timeout(D, f); // Own limit: here."), 0);
    assert_eq!(count("// Own limit: first.\n// More.\ntimeout(D, f)"), 0);
    assert_eq!(count("// Own limit: a.\n\ntimeout(D, f)"), 1);
    assert_eq!(count("// Own limit: a.\nlet x = 1;\ntimeout(D, f)"), 1);
    assert_eq!(count("let x = 1; // Own limit: a.\ntimeout(D, f)"), 1);
    assert_eq!(
        count("// Own limit: a.\nlet w = timeout(\n    D,\n    f,\n);"),
        0
    );
    // The line of the call is the line of the taker.
    assert_eq!(
        count("// Own limit: a.\nassert!(\n    timeout(D, f).await.is_err()\n);"),
        1
    );
    // In library code, only test code counts.
    let text = "fn f() { timeout(D, f) }\n#[cfg(test)]\nfn g() {}\n#[cfg(test)]\n\
                mod tests {\n    timeout(D, f);\n}\n";
    assert_eq!(code_hits(text), ["6: timeout(D, f);".to_owned()]);
    assert_eq!(code_hits("fn f() { timeout(D, f) }"), Vec::<String>::new());
    // A `cfg` with the name `test` among others, and other attributes
    // before the `mod`.
    let text = "fn f() { timeout(D, f) }\n#[cfg(all(test, any(unix)))] // unit\n\
                #[allow(dead_code)]\n\nmod tests {\n    timeout(D, f);\n}\n";
    assert_eq!(code_hits(text), ["6: timeout(D, f);".to_owned()]);
    // A name that only holds `test` is no test `cfg`.
    let text = "#[cfg(feature = \"test_x\")]\nmod a {\n    timeout(D, f);\n}\n";
    assert_eq!(code_hits(text), Vec::<String>::new());
    // A test `mod` with a visibility.
    let text = "#[cfg(test)]\npub(crate) mod tests {\n    timeout(D, f);\n}\n";
    assert_eq!(code_hits(text), ["3: timeout(D, f);".to_owned()]);
    // Test items outside a test `mod`: the item ends at its `}` or at a `;`
    // outside brackets, also with an attribute over lines.
    let text = "#[cfg(test)]\nfn g() {\n    timeout(D, f);\n}\nfn h() { timeout(D, f) }\n";
    assert_eq!(code_hits(text), ["3: timeout(D, f);".to_owned()]);
    let text = "#[cfg(test)]\nconst L: [u8; 2] = [0; 2];\nfn h() { timeout(D, f) }\n";
    assert_eq!(code_hits(text), Vec::<String>::new());
    let text = "#[cfg(test)]\n#[allow(\n    dead_code,\n)]\nfn g() {\n    timeout(D, f);\n}\n\
                fn h() { timeout(D, f) }\n";
    assert_eq!(code_hits(text), ["6: timeout(D, f);".to_owned()]);
    // A `}` in a string does not end the item.
    let text = "#[cfg(test)]\nfn g() {\n    let s = \"}\";\n    timeout(D, f);\n}\n";
    assert_eq!(code_hits(text), ["4: timeout(D, f);".to_owned()]);
    // A deadline always needs a label.
    assert_eq!(count("tokio::time::timeout_at(deadline, f)"), 1);
    assert_eq!(count("// Own limit: a deadline.\ntimeout_at(d, f)"), 0);
    // The seconds of the shared limit, also with a path.
    assert_eq!(
        wait_limit_secs("/// Doc.\nconst WAIT_LIMIT: Duration = Duration::from_secs(15);"),
        Some("15")
    );
    assert_eq!(
        wait_limit_secs(
            "const WAIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(9);"
        ),
        Some("9")
    );
    assert_eq!(
        wait_limit_secs("const OTHER: Duration = Duration::from_secs(1);"),
        None
    );
}

#[test]
fn test_mods_in_other_files_are_found() {
    let mods = |text: &str, kind: Kind| {
        let lines: Vec<&str> = text.lines().collect();
        out_of_line_mods(&lines, &test_lines(&lines, kind))
    };
    let module = |line, name: &str, path: Option<&str>| OutOfLine {
        line,
        name: name.to_owned(),
        path: path.map(str::to_owned),
    };
    // Only in test code: with a test `cfg`, with a visibility and a `#[path]`,
    // and in an inline test `mod`.
    let text = "mod a;\n#[cfg(test)]\nmod tests;\n#[cfg(test)]\n#[path = \"t/x.rs\"]\n\
                pub(crate) mod x;\n#[cfg(test)]\nmod inline {\n    mod helpers; // help\n}\n";
    assert_eq!(
        mods(text, Kind::Code),
        [
            module(2, "tests", None),
            module(5, "x", Some("t/x.rs")),
            module(8, "helpers", None),
        ]
    );
    // On one line with its attributes.
    let text = "#[cfg(test)] #[path = \"y.rs\"] mod y;\n";
    assert_eq!(mods(text, Kind::Code), [module(0, "y", Some("y.rs"))]);
    // In a file of test code, each one. A `mod` with a body or another name
    // is none.
    let text = "mod a;\nmod b {}\nmodule c;\npub mod d;\n";
    assert_eq!(
        mods(text, Kind::Test),
        [module(0, "a", None), module(3, "d", None)]
    );
    // The files: next to a crate root or a `mod.rs`, in the folder of
    // another file, or as `#[path]` says.
    let files = |file: &str, module: &OutOfLine| {
        let files = mod_files(Path::new(file), module);
        files
            .into_iter()
            .map(|f| f.to_str().unwrap().replace('\\', "/"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        files("src/lib.rs", &module(0, "tests", None)),
        ["src/tests.rs", "src/tests/mod.rs"]
    );
    assert_eq!(
        files("src/companion/mod.rs", &module(0, "tests", None)),
        ["src/companion/tests.rs", "src/companion/tests/mod.rs"]
    );
    assert_eq!(
        files("src/mrp.rs", &module(0, "tests", None)),
        ["src/mrp/tests.rs", "src/mrp/tests/mod.rs"]
    );
    assert_eq!(
        files("src/mrp.rs", &module(0, "tests", Some("t.rs"))),
        ["src/t.rs"]
    );
}
