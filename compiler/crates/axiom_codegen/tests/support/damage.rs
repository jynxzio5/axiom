//! Random damage for programs, shared by the tests of `axiom_codegen` and `axiom_cli`.

/// The same numbers every time, so that a failure can be repeated.
pub struct Random(pub u64);

impl Random {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

/// Splits a text into words, signs and spaces.
fn pieces(text: &str) -> Vec<String> {
    let mut pieces: Vec<String> = Vec::new();
    for c in text.chars() {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        match pieces.last_mut() {
            Some(last) if word(c) && last.chars().all(word) || c == ' ' && last.ends_with(' ') => last.push(c),
            _ => pieces.push(c.to_string()),
        }
    }
    pieces
}

/// Changes a program in one of two ways: anywhere, or so that it probably stays a program.
pub fn damage(text: &str, random: &mut Random) -> String {
    if random.below(2) == 0 { damage_lines(text, random) } else { damage_pieces(text, random) }
}

/// Removes, repeats, moves or swaps whole lines, swaps names, and removes `.clone()`, `own` or `mut`.
fn damage_lines(text: &str, random: &mut Random) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    for _ in 0..1 + random.below(2) {
        if lines.len() < 2 {
            break;
        }
        let a = random.below(lines.len());
        let near = (a + random.below(9)).saturating_sub(4).min(lines.len() - 1);
        match random.below(6) {
            0 => {
                lines.remove(a);
            }
            1 => lines.insert(near, lines[a].clone()),
            2 => lines.swap(a, near),
            3 => {
                let all = lines.join("\n");
                let removed = [".clone()", "own ", "mut ", "not ", "return ", "some(", "let ", " -> int"][random.below(8)];
                let places: Vec<usize> = all.match_indices(removed).map(|(i, _)| i).collect();
                if !places.is_empty() {
                    let at = places[random.below(places.len())];
                    lines = format!("{}{}", &all[..at], &all[at + removed.len()..]).lines().map(str::to_string).collect();
                }
            }
            _ => {
                // Another name from a line close by.
                let word = |p: &String| p.starts_with(char::is_alphabetic);
                let (mut here, there) = (pieces(&lines[a]), pieces(&lines[near]));
                let (from, to): (Vec<usize>, Vec<&String>) = ((0..here.len()).filter(|&i| word(&here[i])).collect(), there.iter().filter(|p| word(p)).collect());
                if !from.is_empty() && !to.is_empty() {
                    here[from[random.below(from.len())]] = to[random.below(to.len())].clone();
                    lines[a] = here.concat();
                }
            }
        }
    }
    lines.join("\n") + "\n"
}

/// Removes, swaps, repeats or adds a few pieces.
fn damage_pieces(text: &str, random: &mut Random) -> String {
    let mut all = pieces(text);
    for _ in 0..1 + random.below(3) {
        let (a, b) = (random.below(all.len()), random.below(all.len()));
        match random.below(5) {
            0 => {
                all.remove(a);
            }
            1 => all.swap(a, b),
            2 => all[a] = all[b].clone(),
            3 => all.insert(a, all[b].clone()),
            _ => {
                let extra = ["mut", "own", "{", "}", "(", ")", "[", "]", "\"", "return", "none", "0", "self", ".clone()", "?", "match", "unsafe", "\n", "=>", "Option", "-1", "1.5", "str", "\\", "é", "..", "let"];
                all.insert(a, extra[random.below(extra.len())].to_string());
            }
        }
    }
    all.concat()
}
