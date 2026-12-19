//! Compact backtracking regex engine backing the java.util.regex natives
//! in java25 mode. Supports the everyday subset: literals, `.`, char
//! classes `[a-z]` with negation, `\d \w \s \D \W \S`, quantifiers
//! `* + ? {n} {n,} {n,m}` (greedy and lazy), alternation `|`, capturing
//! groups `(...)` and `(?:...)`, anchors `^ $`.

#[derive(Debug, Clone)]
pub enum Node {
    Char(char),
    Any,
    Class { ranges: Vec<(char, char)>, negated: bool },
    Start,
    End,
    Group { index: usize, node: Box<Node> },
    /// Zero-width lookaround. Java semantics: positive lookarounds record
    /// their captures into the outer match when the assertion holds.
    Look { node: Box<Node>, negated: bool, behind: bool },
    Repeat { node: Box<Node>, min: u32, max: u32, greedy: bool },
    Alt(Vec<Node>),
    Seq(Vec<Node>),
    Empty,
}

#[derive(Debug, Clone)]
pub struct Regex {
    pub root: Node,
    pub n_groups: usize,
    /// Pattern.CASE_INSENSITIVE (with UNICODE_CASE default folding).
    pub ci: bool,
    /// Pattern.MULTILINE: ^ and $ match at line boundaries.
    pub multiline: bool,
    /// Pattern.DOTALL: `.` also matches \n.
    pub dotall: bool,
}

pub fn compile(src: &str) -> Result<Regex, String> {
    compile_flags(src, 0)
}

/// flags: the java.util.regex.Pattern flag bits GGava understands
/// (CASE_INSENSITIVE=2, MULTILINE=8, DOTALL=32); the rest are ignored.
pub fn compile_flags(src: &str, flags: i32) -> Result<Regex, String> {
    let mut p = P { chars: src.chars().collect(), pos: 0, n_groups: 0 };
    let root = p.parse_alt();
    if p.pos < p.chars.len() {
        return Err(format!("unexpected '{}' at {}", p.chars[p.pos], p.pos));
    }
    Ok(Regex {
        root,
        n_groups: p.n_groups,
        ci: flags & 2 != 0,
        multiline: flags & 8 != 0,
        dotall: flags & 32 != 0,
    })
}

struct P {
    chars: Vec<char>,
    pos: usize,
    n_groups: usize,
}

impl P {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }
    fn next(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }
    fn expect(&mut self, want: char) {
        if self.peek() == Some(want) {
            self.next();
        }
    }
    fn parse_alt(&mut self) -> Node {
        let mut branches = vec![self.parse_cat()];
        while self.peek() == Some('|') {
            self.next();
            branches.push(self.parse_cat());
        }
        if branches.len() == 1 {
            branches.pop().unwrap()
        } else {
            Node::Alt(branches)
        }
    }
    fn parse_cat(&mut self) -> Node {
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            items.push(self.parse_repeat());
        }
        match items.len() {
            0 => Node::Empty,
            1 => items.pop().unwrap(),
            _ => Node::Seq(items),
        }
    }
    fn parse_repeat(&mut self) -> Node {
        let atom = self.parse_atom();
        let (min, max) = match self.peek() {
            Some('*') => {
                self.next();
                (0, u32::MAX)
            }
            Some('+') => {
                self.next();
                (1, u32::MAX)
            }
            Some('?') => {
                self.next();
                (0, 1)
            }
            Some('{') => {
                let save = self.pos;
                self.next();
                let mut lo = String::new();
                while let Some(d) = self.peek() {
                    if d.is_ascii_digit() {
                        lo.push(d);
                        self.next();
                    } else {
                        break;
                    }
                }
                if lo.is_empty() {
                    self.pos = save;
                    return atom;
                }
                let minv: u32 = lo.parse().unwrap_or(0);
                let maxv = if self.peek() == Some(',') {
                    self.next();
                    let mut hi = String::new();
                    while let Some(d) = self.peek() {
                        if d.is_ascii_digit() {
                            hi.push(d);
                            self.next();
                        } else {
                            break;
                        }
                    }
                    if hi.is_empty() {
                        u32::MAX
                    } else {
                        hi.parse().unwrap_or(u32::MAX)
                    }
                } else {
                    minv
                };
                if self.peek() == Some('}') {
                    self.next();
                } else {
                    self.pos = save;
                    return atom;
                }
                (minv, maxv)
            }
            _ => return atom,
        };
        let greedy = if self.peek() == Some('?') {
            self.next();
            false
        } else {
            true
        };
        Node::Repeat { node: Box::new(atom), min, max, greedy }
    }
    fn parse_atom(&mut self) -> Node {
        match self.next() {
            Some('(') => {
                if self.peek() == Some('?') {
                    self.next();
                    match self.peek() {
                        // Lookarounds: zero-width assertions (previously
                        // mis-parsed as plain groups — wrong match spans).
                        Some('=') => {
                            self.next();
                            let inner = self.parse_alt();
                            self.expect(')');
                            Node::Look { node: Box::new(inner), negated: false, behind: false }
                        }
                        Some('!') => {
                            self.next();
                            let inner = self.parse_alt();
                            self.expect(')');
                            Node::Look { node: Box::new(inner), negated: true, behind: false }
                        }
                        Some('<') => {
                            self.next();
                            match self.peek() {
                                Some('=') => {
                                    self.next();
                                    let inner = self.parse_alt();
                                    self.expect(')');
                                    Node::Look { node: Box::new(inner), negated: false, behind: true }
                                }
                                Some('!') => {
                                    self.next();
                                    let inner = self.parse_alt();
                                    self.expect(')');
                                    Node::Look { node: Box::new(inner), negated: true, behind: true }
                                }
                                // Named group (?<name>...): numbered like a
                                // plain capturing group (Java counts it too).
                                _ => {
                                    let mut nm = String::new();
                                    while let Some(c2) = self.next() {
                                        if c2 == '>' {
                                            break;
                                        }
                                        nm.push(c2);
                                    }
                                    self.n_groups += 1;
                                    let idx = self.n_groups;
                                    let inner = self.parse_alt();
                                    self.expect(')');
                                    Node::Group { index: idx, node: Box::new(inner) }
                                }
                            }
                        }
                        Some(':') => {
                            self.next();
                            let inner = self.parse_alt();
                            self.expect(')');
                            inner
                        }
                        // Unknown (?X constructs: skip the group body
                        // (balanced) and treat as empty — lenient.
                        _ => {
                            self.next();
                            let inner = self.parse_alt();
                            self.expect(')');
                            let _ = inner;
                            Node::Empty
                        }
                    }
                } else {
                    self.n_groups += 1;
                    let idx = self.n_groups;
                    let inner = self.parse_alt();
                    self.expect(')');
                    Node::Group { index: idx, node: Box::new(inner) }
                }
            }
            Some('[') => self.parse_class(),
            Some('.') => Node::Any,
            Some('^') => Node::Start,
            Some('$') => Node::End,
            Some('\\') => match self.next() {
                Some('d') => Node::Class { ranges: vec![('0', '9')], negated: false },
                Some('D') => Node::Class { ranges: vec![('0', '9')], negated: true },
                Some('w') => Node::Class {
                    ranges: vec![('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')],
                    negated: false,
                },
                Some('W') => Node::Class {
                    ranges: vec![('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')],
                    negated: true,
                },
                Some('s') => Node::Class {
                    ranges: vec![(' ', ' '), ('\t', '\t'), ('\n', '\n'), ('\r', '\r')],
                    negated: false,
                },
                Some('S') => Node::Class {
                    ranges: vec![(' ', ' '), ('\t', '\t'), ('\n', '\n'), ('\r', '\r')],
                    negated: true,
                },
                Some('n') => Node::Char('\n'),
                Some('t') => Node::Char('\t'),
                Some('Q') => {
                    // \Q...\E: quoted literal; trailing \E optional.
                    let mut nodes = Vec::new();
                    loop {
                        match self.next() {
                            Some('\\') if self.peek() == Some('E') => {
                                self.next();
                                break;
                            }
                            Some(c) => nodes.push(Node::Char(c)),
                            None => break,
                        }
                    }
                    match nodes.len() {
                        0 => Node::Empty,
                        1 => nodes.pop().unwrap(),
                        _ => Node::Seq(nodes),
                    }
                }
                Some(c) => Node::Char(c),
                None => Node::Empty,
            },
            Some(c) => Node::Char(c),
            None => Node::Empty,
        }
    }
    fn parse_class(&mut self) -> Node {
        let mut negated = false;
        if self.peek() == Some('^') {
            negated = true;
            self.next();
        }
        let mut ranges = Vec::new();
        let mut first = true;
        loop {
            let c = match self.next() {
                Some(']') if !first => break,
                Some(c) => c,
                None => break,
            };
            first = false;
            let lo = if c == '\\' {
                match self.next() {
                    Some('d') => {
                        ranges.push(('0', '9'));
                        continue;
                    }
                    Some('w') => {
                        ranges.push(('a', 'z'));
                        ranges.push(('A', 'Z'));
                        ranges.push(('0', '9'));
                        ranges.push(('_', '_'));
                        continue;
                    }
                    Some('s') => {
                        ranges.push((' ', ' '));
                        ranges.push(('\t', '\t'));
                        ranges.push(('\n', '\n'));
                        continue;
                    }
                    Some(e) => e,
                    None => break,
                }
            } else {
                c
            };
            if self.peek() == Some('-') && self.chars.get(self.pos + 1).copied() != Some(']') {
                self.next();
                let hi = self.next().unwrap_or(lo);
                ranges.push((lo, hi));
            } else {
                ranges.push((lo, lo));
            }
        }
        Node::Class { ranges, negated }
    }
}

pub struct MatchResult {
    /// group index → (start, end); index 0 = whole match.
    pub groups: Vec<(usize, usize)>,
}

const STEP_LIMIT: usize = 2_000_000;

struct M<'a> {
    text: &'a [char],
    steps: usize,
    ci: bool,
    multiline: bool,
    dotall: bool,
}

impl<'a> M<'a> {
    fn class_match(ranges: &[(char, char)], negated: bool, c: char) -> bool {
        let hit = ranges.iter().any(|(lo, hi)| c >= *lo && c <= *hi);
        hit != negated
    }

    /// Matches `node` at `pos`; `k` continues with the rest of the chain.
    fn m(&mut self, node: &Node, pos: usize, groups: &mut [(usize, usize)], k: &mut dyn FnMut(&mut Self, usize, &mut [(usize, usize)]) -> bool) -> bool {
        self.steps += 1;
        if self.steps > STEP_LIMIT {
            return false;
        }
        match node {
            Node::Empty => k(self, pos, groups),
            Node::Char(c) => {
                let hit = match self.text.get(pos) {
                    Some(&t) if self.ci => t.to_lowercase().eq(c.to_lowercase()) || t == *c,
                    Some(&t) => t == *c,
                    None => false,
                };
                if hit {
                    k(self, pos + 1, groups)
                } else {
                    false
                }
            }
            Node::Any => {
                if pos < self.text.len() && (self.dotall || self.text[pos] != '\n') {
                    k(self, pos + 1, groups)
                } else {
                    false
                }
            }
            Node::Look { node, negated, behind } => {
                let saved: Vec<(usize, usize)> = groups.to_vec();
                let mut g2: Vec<(usize, usize)> = vec![(0, 0); groups.len()];
                let hit = if *behind {
                    let mut found = false;
                    for st in (0..=pos).rev() {
                        let ok = self.m(node, st, &mut g2, &mut |_s2, p2, _g2| p2 == pos);
                        if ok {
                            found = true;
                            break;
                        }
                        if st == 0 {
                            break;
                        }
                    }
                    found
                } else {
                    self.m(node, pos, &mut g2, &mut |_s2, _p2, _g2| true)
                };
                if hit == *negated {
                    return false;
                }
                let ok = if hit && !*negated {
                    // Positive lookarounds record their captures (Java).
                    for i in 0..groups.len() {
                        if g2[i].0 != 0 || g2[i].1 != 0 {
                            groups[i] = g2[i];
                        }
                    }
                    k(self, pos, groups)
                } else {
                    k(self, pos, groups)
                };
                if !ok {
                    groups.copy_from_slice(&saved);
                }
                ok
            }
            Node::Class { ranges, negated } => {
                if let Some(&c) = self.text.get(pos) {
                    if Self::class_match(ranges, *negated, c) {
                        return k(self, pos + 1, groups);
                    }
                }
                false
            }
            Node::Start => {
                let at_boundary = pos == 0 || (self.multiline && pos > 0 && self.text[pos - 1] == '\n');
                if at_boundary {
                    k(self, pos, groups)
                } else {
                    false
                }
            }
            Node::End => {
                let at_boundary = pos == self.text.len()
                    || (self.multiline && self.text.get(pos) == Some(&'\n'));
                if at_boundary {
                    k(self, pos, groups)
                } else {
                    false
                }
            }
            Node::Group { index, node } => {
                let start = pos;
                let idx = *index;
                let saved = groups[idx].clone();
                let ok = self.m(node, pos, groups, &mut |s2, p2, g2| {
                    let prev = g2[idx];
                    g2[idx] = (start, p2);
                    if k(s2, p2, g2) {
                        true
                    } else {
                        g2[idx] = prev;
                        false
                    }
                });
                if !ok {
                    groups[idx] = saved;
                }
                ok
            }
            Node::Seq(items) => self.seq(items, 0, pos, groups, k),
            Node::Alt(branches) => {
                for b in branches {
                    if self.m(b, pos, groups, k) {
                        return true;
                    }
                }
                false
            }
            Node::Repeat { node, min, max, greedy } => {
                self.repeat(node, *min, *max, *greedy, 0, pos, groups, k)
            }
        }
    }

    fn seq(
        &mut self,
        items: &[Node],
        i: usize,
        pos: usize,
        groups: &mut [(usize, usize)],
        k: &mut dyn FnMut(&mut Self, usize, &mut [(usize, usize)]) -> bool,
    ) -> bool {
        if i == items.len() {
            return k(self, pos, groups);
        }
        self.m(&items[i], pos, groups, &mut |s2, p2, g2| s2.seq(items, i + 1, p2, g2, k))
    }

    #[allow(clippy::too_many_arguments)]
    fn repeat(
        &mut self,
        node: &Node,
        min: u32,
        max: u32,
        greedy: bool,
        count: u32,
        pos: usize,
        groups: &mut [(usize, usize)],
        k: &mut dyn FnMut(&mut Self, usize, &mut [(usize, usize)]) -> bool,
    ) -> bool {
        let can_more = count < max;
        if greedy {
            if can_more {
                let progressed = self.m(node, pos, groups, &mut |s2, p2, g2| {
                    if p2 == pos && count >= min {
                        return false; // zero-width loop guard
                    }
                    s2.repeat(node, min, max, greedy, count + 1, p2, g2, k)
                });
                if progressed {
                    return true;
                }
            }
            if count >= min {
                return k(self, pos, groups);
            }
            false
        } else {
            if count >= min && k(self, pos, groups) {
                return true;
            }
            if can_more {
                return self.m(node, pos, groups, &mut |s2, p2, g2| {
                    if p2 == pos && count >= min {
                        return false;
                    }
                    s2.repeat(node, min, max, greedy, count + 1, p2, g2, k)
                });
            }
            false
        }
    }

    /// Anchored run: match the whole regex starting exactly at `start`,
    /// continuing as far as it can (not requiring end-of-text).
    fn run_at(&mut self, root: &Node, start: usize, groups: &mut [(usize, usize)], to_end: bool) -> Option<(usize, usize)> {
        let mut end_pos = start;
        let ok = self.m(root, start, groups, &mut |s2, p2, _g2| {
            end_pos = p2;
            if to_end {
                p2 == s2.text.len()
            } else {
                true
            }
        });
        if ok {
            Some((start, end_pos))
        } else {
            None
        }
    }
}

/// Finds a match starting at or after `from`. Returns the groups
/// (index 0 = whole match).
pub fn find(regex: &Regex, text: &[char], from: usize, to_end: bool) -> Option<MatchResult> {
    let mut start = from;
    loop {
        if start > text.len() {
            return None;
        }
        let mut groups: Vec<(usize, usize)> = vec![(0, 0); regex.n_groups + 1];
        let mut m = M { text, steps: 0, ci: regex.ci, multiline: regex.multiline, dotall: regex.dotall };
        if let Some((s, e)) = m.run_at(&regex.root, start, &mut groups, to_end) {
            groups[0] = (s, e);
            return Some(MatchResult { groups });
        }
        if to_end {
            return None;
        }
        start += 1;
    }
}

/// replaceAll with $n back-references in the replacement.
pub fn replace_all(regex: &Regex, text: &str, repl: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut pos = 0usize;
    loop {
        match find(regex, &chars, pos, false) {
            Some(mr) => {
                let (s, e) = mr.groups[0];
                for &c in &chars[pos..s] {
                    out.push(c);
                }
                let repl_chars: Vec<char> = repl.chars().collect();
                let mut i = 0;
                while i < repl_chars.len() {
                    if repl_chars[i] == '$' && i + 1 < repl_chars.len() && repl_chars[i + 1].is_ascii_digit() {
                        let g = repl_chars[i + 1] as usize - '0' as usize;
                        if g < mr.groups.len() {
                            let (gs, ge) = mr.groups[g];
                            for &c in &chars[gs..ge] {
                                out.push(c);
                            }
                        }
                        i += 2;
                    } else {
                        out.push(repl_chars[i]);
                        i += 1;
                    }
                }
                if e == s {
                    if e < chars.len() {
                        out.push(chars[e]);
                    }
                    pos = e + 1;
                } else {
                    pos = e;
                }
                if pos > chars.len() {
                    break;
                }
            }
            None => break,
        }
    }
    for &c in &chars[pos.min(chars.len())..] {
        out.push(c);
    }
    out
}

/// Java String.split(regex, 0) semantics: trailing empty strings removed.
pub fn split(regex: &Regex, text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut parts: Vec<String> = Vec::new();
    let mut last = 0usize;
    let mut pos = 0usize;
    loop {
        match find(regex, &chars, pos, false) {
            Some(mr) => {
                let (s, e) = mr.groups[0];
                if s == e && s == chars.len() {
                    break;
                }
                parts.push(chars[last..s].iter().collect());
                last = e;
                pos = if e == s { e + 1 } else { e };
                if pos > chars.len() {
                    break;
                }
            }
            None => break,
        }
    }
    parts.push(chars[last.min(chars.len())..].iter().collect());
    while parts.len() > 1 && parts.last().map(|p| p.is_empty()).unwrap_or(false) {
        parts.pop();
    }
    parts
}
