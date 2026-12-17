// Orden de textos: lo mismo que `a.localeCompare(b, 'es')` de JavaScript (ICU, español).
// Se usa ICU4X con los datos de CLDR, los mismos de V8, para que las listas queden en el mismo orden que en Node.
use icu_collator::options::{CollatorOptions, Strength};
use icu_collator::{Collator, CollatorBorrowed};
use icu_locale::locale;
use std::cmp::Ordering;
use std::sync::OnceLock;

struct Colacionadores {
    /// `localeCompare(b, 'es')`: distingue acentos y mayúsculas.
    completo: CollatorBorrowed<'static>,
    /// `localeCompare(b, 'es', { sensitivity: 'base' })`: solo letras base.
    base: CollatorBorrowed<'static>,
}

fn colacionadores() -> &'static Colacionadores {
    static C: OnceLock<Colacionadores> = OnceLock::new();
    C.get_or_init(|| {
        let completo = Collator::try_new(locale!("es").into(), CollatorOptions::default()).expect("orden: datos de español");
        let mut o = CollatorOptions::default();
        o.strength = Some(Strength::Primary);
        let base = Collator::try_new(locale!("es").into(), o).expect("orden: datos de español");
        Colacionadores { completo, base }
    })
}

pub fn comparar(a: &str, b: &str) -> Ordering { colacionadores().completo.compare(a, b) }
pub fn comparar_base(a: &str, b: &str) -> Ordering { colacionadores().base.compare(a, b) }

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn orden_en_espanol() {
        let mut v = vec!["zelda", "ñandú", "nube", "Árbol", "arbol", "10 años", "2 pasos", "_x", "a b", "ab"];
        v.sort_by(|a, b| comparar(a, b));
        // Signos primero, luego números, luego letras; el espacio va antes que las letras; la ñ después de la n.
        assert_eq!(v, ["_x", "10 años", "2 pasos", "a b", "ab", "arbol", "Árbol", "nube", "ñandú", "zelda"]);
        assert_eq!(comparar_base("Árbol", "arbol"), Ordering::Equal);
        assert_ne!(comparar("Árbol", "arbol"), Ordering::Equal);
    }
}
