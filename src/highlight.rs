//! 轻量语法着色：把代码转成 Slint StyledText 的 CommonMark + <font> 标记。
//! 不追求完整 AST，只覆盖常见关键字 / 字符串 / 注释 / 数字。

pub fn to_markup(code: &str, lang: &str, dark: bool) -> String {
    let (kw_color, str_color, com_color, num_color) = if dark {
        ("#ff7b72", "#a5d6ff", "#8b949e", "#79c0ff")
    } else {
        ("#cf222e", "#0a3069", "#6e7781", "#0550ae")
    };
    let lang = lang.to_ascii_lowercase();
    let hash_comments = matches!(
        lang.as_str(),
        "python" | "shell" | "bash" | "ruby" | "yaml" | "toml" | "ini" | "makefile" | "dockerfile"
    );
    let keywords: &[&str] = &[
        "as",
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "crate",
        "def",
        "default",
        "do",
        "else",
        "enum",
        "export",
        "extends",
        "extern",
        "false",
        "finally",
        "float",
        "fn",
        "for",
        "from",
        "func",
        "function",
        "if",
        "impl",
        "import",
        "in",
        "interface",
        "let",
        "loop",
        "match",
        "mod",
        "move",
        "mut",
        "namespace",
        "new",
        "none",
        "null",
        "package",
        "pass",
        "private",
        "protected",
        "pub",
        "public",
        "raise",
        "ref",
        "return",
        "self",
        "some",
        "static",
        "struct",
        "super",
        "switch",
        "this",
        "throw",
        "trait",
        "true",
        "try",
        "type",
        "unsafe",
        "use",
        "var",
        "void",
        "where",
        "while",
        "with",
    ];
    let mut out = String::with_capacity(code.len() + code.len() / 4);
    let mut i = 0usize;
    let bytes = code.as_bytes();
    while i < bytes.len() {
        let rest = &code[i..];
        if rest.starts_with("//")
            || (rest.starts_with('#') && hash_comments)
            || rest.starts_with("--") && matches!(lang.as_str(), "sql" | "lua" | "haskell")
        {
            let end = rest.find('\n').unwrap_or(rest.len());
            out.push_str(&format!(
                "<font color=\"{com_color}\">{}</font>",
                esc(&rest[..end])
            ));
            i += end;
            continue;
        }
        if rest.starts_with("/*") {
            let end = rest.find("*/").map(|x| x + 2).unwrap_or(rest.len());
            out.push_str(&format!(
                "<font color=\"{com_color}\">{}</font>",
                esc(&rest[..end])
            ));
            i += end;
            continue;
        }
        let c = rest.chars().next().unwrap();
        if c == '\r' {
            i += 1;
            continue;
        }
        if c == '\n' {
            out.push_str("  \n");
            i += 1;
            continue;
        }
        if c == ' ' {
            out.push_str("&nbsp;");
            i += 1;
            continue;
        }
        if c == '\t' {
            out.push_str("&nbsp;&nbsp;&nbsp;&nbsp;");
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' || c == '\x60' {
            let quote = c;
            let mut j = i + c.len_utf8();
            let mut escaped = false;
            while j < bytes.len() {
                let cc = code[j..].chars().next().unwrap();
                j += cc.len_utf8();
                if escaped {
                    escaped = false;
                    continue;
                }
                if cc == '\\' {
                    escaped = true;
                    continue;
                }
                if cc == quote {
                    break;
                }
                if cc == '\n' {
                    break;
                }
            }
            out.push_str(&format!(
                "<font color=\"{str_color}\">{}</font>",
                esc(&code[i..j])
            ));
            i = j;
            continue;
        }
        if c.is_ascii_digit() {
            let mut j = i + 1;
            while j < bytes.len() {
                let cc = code[j..].chars().next().unwrap();
                if cc.is_ascii_alphanumeric() || cc == '_' || cc == '.' {
                    j += cc.len_utf8();
                } else {
                    break;
                }
            }
            out.push_str(&format!(
                "<font color=\"{num_color}\">{}</font>",
                esc(&code[i..j])
            ));
            i = j;
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let mut j = i + c.len_utf8();
            while j < bytes.len() {
                let cc = code[j..].chars().next().unwrap();
                if cc.is_ascii_alphanumeric() || cc == '_' {
                    j += cc.len_utf8();
                } else {
                    break;
                }
            }
            let ident = &code[i..j];
            if keywords.contains(&ident.to_ascii_lowercase().as_str())
                && ident.chars().all(|x| !x.is_ascii_uppercase())
            {
                out.push_str(&format!("<font color=\"{kw_color}\">{}</font>", esc(ident)));
            } else {
                out.push_str(&esc(ident));
            }
            i = j;
            continue;
        }
        out.push_str(&esc(&c.to_string()));
        i += c.len_utf8();
    }
    out
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '*' => o.push_str("&#42;"),
            '_' => o.push_str("&#95;"),
            '[' => o.push_str("&#91;"),
            ']' => o.push_str("&#93;"),
            '\x60' => o.push_str("&#96;"),
            '\\' => o.push_str("&#92;"),
            '#' => o.push_str("&#35;"),
            '!' => o.push_str("&#33;"),
            '|' => o.push_str("&#124;"),
            '~' => o.push_str("&#126;"),
            '^' => o.push_str("&#94;"),
            '$' => o.push_str("&#36;"),
            '\n' => o.push_str("  \n"),
            ' ' => o.push_str("&nbsp;"),
            '\t' => o.push_str("&nbsp;&nbsp;&nbsp;&nbsp;"),
            _ => o.push(c),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_keywords_strings_comments() {
        let m = to_markup("let x = \"hi\"; // c\n123", "rust", false);
        assert!(m.contains("<font color=\"#cf222e\">let</font>"), "{m}");
        assert!(m.contains("<font color=\"#0a3069\">\"hi\"</font>"));
        assert!(m.contains("<font color=\"#6e7781\">//&nbsp;c</font>"));
        assert!(m.contains("<font color=\"#0550ae\">123</font>"));
    }

    #[test]
    fn escapes_markdown_specials() {
        let m = to_markup("a < b && *x*", "text", false);
        assert!(m.contains("&lt;"));
        assert!(m.contains("&amp;"));
        assert!(m.contains("&#42;"));
    }
}
