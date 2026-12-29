//! Locate the first JSON byte of a whitelisted Bedrock text command without rewriting its prefix.
//! Commands are data; never execute a command or send it or its selectors to a service.
use regex::Regex;
use std::sync::LazyLock;
const S: &str = r"@[pares](?:\[[A-Za-z0-9_=,!:.+-]*\])?";
const C: &str = r"(?:[~^](?:[-+]?(?:\d+(?:\.\d*)?|\.\d+))?|[-+]?(?:\d+(?:\.\d*)?|\.\d+))";
const B: &str = r"[A-Za-z0-9_:.+-]+";
static DISPLAY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)^\s*/?(?:(?:minecraft:)?tellraw\s+{S}\s+|(?:minecraft:)?titleraw\s+{S}\s+(?:title|subtitle|actionbar)\s+)")).unwrap()
});
static EX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*/?(?:minecraft:)?execute\s+").unwrap());
static LEGACY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)^{S}\s+{C}\s+{C}\s+{C}\s+(?:detect\s+{C}\s+{C}\s+{C}\s+{B}\s+-?\d+\s+)?"
    ))
    .unwrap()
});
static MODERN: LazyLock<Regex> = LazyLock::new(|| {
    let v = format!(r"{C}\s+{C}\s+{C}");
    let clause = format!(
        r"(?:(?:as|at)\s+{S}|positioned\s+(?:as\s+{S}|{v})|(?:if|unless)\s+(?:entity\s+{S}|block\s+{v}\s+{B})|in\s+(?:overworld|nether|the_end)|anchored\s+(?:eyes|feet)|align\s+[xyz]{{1,3}})"
    );
    Regex::new(&format!(r"(?i)^(?:{clause}\s+)*run\s+")).unwrap()
});
pub fn message_start(s: &str) -> Option<usize> {
    if s.contains(['\n', '\r']) {
        return None;
    }
    let mut at = 0;
    for _ in 0..9 {
        let remaining = &s[at..];
        if let Some(m) = DISPLAY.find(remaining) {
            return Some(at + m.end());
        }
        let exec = EX.find(remaining)?;
        at += exec.end();
        let tail = &s[at..];
        let end = LEGACY.find(tail).or_else(|| MODERN.find(tail))?;
        at += end.end();
    }
    None
}
