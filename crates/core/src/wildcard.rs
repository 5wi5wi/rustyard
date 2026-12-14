//! Case-insensitive `*` / `?` wildcard matching for manifest asset patterns.

pub fn matches(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ti));
            pi += 1;
        } else if let Some((sp, st)) = star {
            pi = sp + 1;
            ti = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn wildcards() {
        assert!(matches("*.AppImage", "zed-x86_64.appimage"));
        assert!(matches("*apple-darwin*", "app-aarch64-apple-darwin.tar.gz"));
        assert!(matches("app-?.zip", "app-1.zip"));
        assert!(!matches("app-?.zip", "app-10.zip"));
        assert!(!matches("*.deb", "app.rpm"));
        assert!(matches("*", ""));
        assert!(matches("a*b*c", "aXXbYYc"));
    }
}
