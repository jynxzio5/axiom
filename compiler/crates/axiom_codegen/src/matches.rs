//! `match`: tests the cases from top to bottom and runs the first that fits.

use crate::function::Function;
use axiom_check::program::{MatchValue, Pattern};
use axiom_check::types::Ty;

impl Function<'_, '_> {
    /// Runs a `match`. Its value, if it has one, is written to `out`.
    pub fn match_value(&mut self, matched: &MatchValue, ty: &Ty, out: Option<&str>) {
        let subject_ty = self.ty(&matched.subject.ty);
        // With `own`, the cases take the parts; otherwise the subject stays complete.
        let own = matched.own && self.owns_memory(&subject_ty);
        let subject = if own { self.take(&matched.subject) } else { self.read(&matched.subject) };
        // Parts are found by their address, so numbers get one too.
        let subject = if self.scalar(&subject_ty).is_some() {
            let slot = self.slot(&subject_ty);
            self.store(&subject_ty, &subject, &slot);
            slot
        } else {
            subject
        };
        let after = self.label();
        for arm in &matched.arms {
            let next = self.label();
            self.test(&arm.pattern, &subject_ty, &subject, &next);
            self.open();
            self.bind_parts(&arm.pattern, &subject_ty, &subject, own);
            self.statements(&arm.body);
            if let Some(value) = &arm.value {
                self.open();
                match out {
                    Some(out) => self.write(value, out),
                    None => {
                        self.read(value);
                    }
                }
                self.close();
            }
            self.close();
            self.jump(&after);
            self.start(&next);
        }
        // The checker made sure that one case fits.
        self.end("unreachable");
        self.start(&after);
        let _ = ty;
    }

    /// Goes to `next` if the value doesn't fit the pattern.
    fn test(&mut self, pattern: &Pattern, ty: &Ty, at: &str, next: &str) {
        let fits = match pattern {
            Pattern::Any | Pattern::Bind(_) => return,
            Pattern::Int(number) => {
                let (scalar, value) = (self.scalar(ty).expect("a number"), self.load(ty, at));
                self.value(&format!("icmp eq {scalar} {value}, {number}"))
            }
            Pattern::Bool(yes) => {
                let value = self.load(ty, at);
                self.value(&format!("icmp eq i1 {value}, {yes}"))
            }
            Pattern::Text(text) => {
                let fixed = self.fixed_text(text);
                self.equal(ty, at, &fixed)
            }
            Pattern::Variant(variant, _) if self.g.layouts.nullable(ty) => {
                let value = self.load(ty, at);
                self.value(&format!("icmp {} ptr {value}, null", if *variant == 0 { "ne" } else { "eq" }))
            }
            Pattern::Variant(variant, _) => {
                let tag = self.value(&format!("load i32, ptr {at}"));
                self.value(&format!("icmp eq i32 {tag}, {variant}"))
            }
        };
        let good = self.label();
        self.branch(&fits, &good, next);
        self.start(&good);
        if let Pattern::Variant(variant, parts) = pattern {
            for (part, (part_ty, part_at)) in parts.iter().zip(self.parts_at(ty, *variant, at)) {
                self.test(part, &part_ty, &part_at, next);
            }
        }
    }

    fn parts_at(&mut self, ty: &Ty, variant: usize, at: &str) -> Vec<(Ty, String)> {
        let nullable = self.g.layouts.nullable(ty);
        let parts = self.g.layouts.parts(ty, variant);
        parts.into_iter().map(|(part, offset)| (part, if nullable { at.to_string() } else { self.offset(at, offset) })).collect()
    }

    /// Gives the pattern's variables their values. With `own`, parts without a name are freed.
    fn bind_parts(&mut self, pattern: &Pattern, ty: &Ty, at: &str, own: bool) {
        match pattern {
            Pattern::Bind(id) => self.bind(*id, ty, at),
            Pattern::Variant(variant, parts) => {
                for (part, (part_ty, part_at)) in parts.iter().zip(self.parts_at(ty, *variant, at)) {
                    self.bind_parts(part, &part_ty, &part_at, own);
                }
            }
            _ if own => self.free(at, ty),
            _ => {}
        }
    }
}
