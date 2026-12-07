//! Bounded recursive-descent inline calculator supporting `+`, `-`, `*`, `/`, parentheses,
//! unary negation, and overflow-safe formatting.

const MAX_EXPR_LEN: usize = 256;
const MAX_NESTING_DEPTH: usize = 32;
/// Maximum exact integer magnitude representable in IEEE-754 `f64` (`2^53`).
const MAX_EXACT_F64_INT: f64 = 9_007_199_254_740_992.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Token {
    Num(f64),
    Plus,
    Minus,
    Star,
    Slash,
    LParen,
    RParen,
}

/// Evaluates arithmetic expressions (`128 * 4`, `(2 + 3) * 4`, `10 - 3 + 2`) for instant answers.
///
/// Returns `None` for plain single numbers, invalid syntax, division by zero, or non-finite values.
pub fn eval_quick_calc(input: &str) -> Option<String> {
    let s = input.trim();
    if s.len() < 3 || s.len() > MAX_EXPR_LEN {
        return None;
    }
    let tokens = tokenize(s)?;
    let has_binary_op = tokens
        .iter()
        .any(|t| matches!(t, Token::Plus | Token::Minus | Token::Star | Token::Slash));
    let num_count = tokens.iter().filter(|t| matches!(t, Token::Num(_))).count();
    if !has_binary_op || num_count < 2 {
        return None;
    }

    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
    };
    let res = parser.parse_expr(0)?;
    if parser.pos != tokens.len() || !res.is_finite() {
        return None;
    }
    format_number(res)
}

fn tokenize(s: &str) -> Option<Vec<Token>> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b' ' | b'\t' => i += 1,
            b'+' => {
                out.push(Token::Plus);
                i += 1;
            }
            b'-' => {
                out.push(Token::Minus);
                i += 1;
            }
            b'*' => {
                out.push(Token::Star);
                i += 1;
            }
            b'/' => {
                out.push(Token::Slash);
                i += 1;
            }
            b'(' => {
                out.push(Token::LParen);
                i += 1;
            }
            b')' => {
                out.push(Token::RParen);
                i += 1;
            }
            b'0'..=b'9' | b'.' => {
                let start = i;
                let mut seen_dot = false;
                while i < bytes.len() {
                    match bytes[i] {
                        b'0'..=b'9' => i += 1,
                        b'.' if !seen_dot => {
                            seen_dot = true;
                            i += 1;
                        }
                        _ => break,
                    }
                }
                let val = s[start..i].parse::<f64>().ok()?;
                if !val.is_finite() {
                    return None;
                }
                out.push(Token::Num(val));
            }
            _ => return None,
        }
    }
    Some(out)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.pos).copied()
    }

    fn parse_expr(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_NESTING_DEPTH {
            return None;
        }
        let mut lhs = self.parse_term(depth)?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Plus => {
                    self.pos += 1;
                    lhs += self.parse_term(depth)?;
                }
                Token::Minus => {
                    self.pos += 1;
                    lhs -= self.parse_term(depth)?;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_term(&mut self, depth: usize) -> Option<f64> {
        let mut lhs = self.parse_factor(depth)?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Star => {
                    self.pos += 1;
                    lhs *= self.parse_factor(depth)?;
                }
                Token::Slash => {
                    self.pos += 1;
                    let rhs = self.parse_factor(depth)?;
                    if rhs.abs() < f64::EPSILON {
                        return None;
                    }
                    lhs /= rhs;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_factor(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_NESTING_DEPTH {
            return None;
        }
        match self.peek()? {
            Token::Num(n) => {
                self.pos += 1;
                Some(n)
            }
            Token::Minus => {
                self.pos += 1;
                Some(-self.parse_factor(depth + 1)?)
            }
            Token::Plus => {
                self.pos += 1;
                self.parse_factor(depth + 1)
            }
            Token::LParen => {
                self.pos += 1;
                let inner = self.parse_expr(depth + 1)?;
                if self.peek() != Some(Token::RParen) {
                    return None;
                }
                self.pos += 1;
                Some(inner)
            }
            _ => None,
        }
    }
}

fn format_number(res: f64) -> Option<String> {
    if !res.is_finite() {
        return None;
    }
    let clean = if res == 0.0 { 0.0 } else { res };
    if clean.abs() >= MAX_EXACT_F64_INT {
        return Some(format!("{clean:.6e}"));
    }
    if clean.fract().abs() < 1e-9 {
        return Some(format!("{}", clean.round() as i64));
    }
    Some(
        format!("{clean:.4}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::eval_quick_calc;

    #[test]
    fn evaluates_precedence_chaining_parentheses_and_negatives() {
        assert_eq!(eval_quick_calc("128 * 4").as_deref(), Some("512"));
        assert_eq!(eval_quick_calc("1920 / 16").as_deref(), Some("120"));
        assert_eq!(eval_quick_calc("5 / 2").as_deref(), Some("2.5"));
        assert_eq!(eval_quick_calc("10 - 3 + 2").as_deref(), Some("9"));
        assert_eq!(eval_quick_calc("2 + 3 * 4").as_deref(), Some("14"));
        assert_eq!(eval_quick_calc("(2 + 3) * 4").as_deref(), Some("20"));
        assert_eq!(eval_quick_calc("-5 + 12").as_deref(), Some("7"));
    }

    #[test]
    fn rejects_invalid_div_zero_and_deep_nesting_and_formats_huge_safely() {
        assert_eq!(eval_quick_calc("10 / 0"), None);
        assert_eq!(eval_quick_calc("potplayer"), None);
        assert_eq!(eval_quick_calc("2024"), None);

        let deep = format!("{}1+1{}", "(".repeat(40), ")".repeat(40));
        assert_eq!(eval_quick_calc(&deep), None);

        // Must never silently saturate to i64::MAX (9223372036854775807)
        let huge = eval_quick_calc("100000000000000000000 * 2").expect("finite result");
        assert!(
            huge.contains('e'),
            "expected scientific notation, got {huge}"
        );
        assert_ne!(huge, i64::MAX.to_string());
    }
}
