//! Калькулятор для лаунчера: + − × ÷ % ^ дужки, унарний мінус, кома або крапка як роздільник.
//! Повертає None, якщо рядок не схожий на вираз (тоді це звичайний пошук).

struct P<'a> {
    s: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i] == b' ' {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.s.get(self.i) == Some(&c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        loop {
            if self.eat(b'+') {
                v += self.term()?;
            } else if self.eat(b'-') {
                v -= self.term()?;
            } else {
                return Some(v);
            }
        }
    }
    fn term(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        loop {
            if self.eat(b'*') {
                v *= self.power()?;
            } else if self.eat(b'/') {
                v /= self.power()?;
            } else if self.eat(b'%') {
                v %= self.power()?;
            } else {
                return Some(v);
            }
        }
    }
    fn power(&mut self) -> Option<f64> {
        let b = self.unary()?;
        if self.eat(b'^') { Some(b.powf(self.power()?)) } else { Some(b) }
    }
    fn unary(&mut self) -> Option<f64> {
        if self.eat(b'-') {
            return Some(-self.unary()?);
        }
        if self.eat(b'(') {
            let v = self.expr()?;
            return self.eat(b')').then_some(v);
        }
        self.ws();
        let start = self.i;
        while self.i < self.s.len() && (self.s[self.i].is_ascii_digit() || self.s[self.i] == b'.') {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok()
    }
}

pub fn eval(input: &str) -> Option<f64> {
    let s = input.trim().replace(',', ".").replace(['×', 'x', 'х'], "*").replace(['÷', ':'], "/").replace('−', "-");
    // має бути хоча б одна операція й лише «калькуляторні» символи — інакше це пошук
    if !s.bytes().any(|c| b"+-*/%^".contains(&c)) || !s.bytes().all(|c| b"0123456789.+-*/%^() ".contains(&c)) {
        return None;
    }
    let mut p = P { s: s.as_bytes(), i: 0 };
    let v = p.expr()?;
    p.ws();
    (p.i == s.len() && v.is_finite()).then_some(v)
}

pub fn format(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.10}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn works() {
        assert_eq!(eval("2+2*2"), Some(6.0));
        assert_eq!(eval("(2+2)*2"), Some(8.0));
        assert_eq!(eval("2^10"), Some(1024.0));
        assert_eq!(eval("-3+5"), Some(2.0));
        assert_eq!(eval("1,5 × 4"), Some(6.0));
        assert_eq!(eval("100/8"), Some(12.5));
        assert_eq!(eval("chrome"), None);
        assert_eq!(eval("42"), None);
        assert_eq!(format(1.0 / 3.0), "0.3333333333");
    }
}
