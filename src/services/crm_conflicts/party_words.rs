//! What the words of an opposing party say: somebody's name, or only that there is somebody (ADR 0025).

use std::collections::HashSet;
use std::sync::LazyLock;

use unicode_normalization::char::is_combining_mark;

use super::matching::normalize_name;

/// A list as a set: a check looks up every word of thousands of texts.
type Words = LazyLock<HashSet<&'static str>>;

/// Words that name nobody: "João Lima e outros", "réus desconhecidos", "não informado", "em apuração", "sua esposa". Also
/// the labels and the civil status that stand beside a name, which are the same in thousands of cases.
static NOBODY: Words = LazyLock::new(|| {
    "
    ainda al algum alguma aplica apuracao apurar ato confirmar consta contraria contrarias contrario contrarios
    definicao definida definido definir demais desconhecida desconhecidas desconhecido desconhecidos diversas diversos
    et ha houve identificada identificado identificados identificar ignorada ignorado incerta incerto incertos indefinida
    indefinido indeterminado inexistente informacao informada informado informar justica levantamento localizada
    localizado momento nada nao nenhum nenhuma neste outra outras outro outros parte partes pendente possui pessoa pessoas
    preencher sabe se segredo sei sem seu seus sigilo sigiloso sob sua suas tem terceira terceiras terceiro terceiros
    varias varios verificar
    adv advogada advogado agravada agravado apelada apelado autor autora autores cnpj cpf demandada demandado denunciada
    denunciado devedor devedora embargada embargado executada executado exequente impetrado inscrita inscrito interessada
    interessado interessados litisconsorte litisconsortes oab polo passivo passiva re recorrida recorrido reclamada
    reclamado reclamante requerente requerida requerido requeridos res reu reus rg
    aposentada aposentado autonoma autonomo comerciante empresaria empresario motorista portador portadora professor
    professora
    brasileira brasileiro brasileiros capaz casada casado casados companheira companheiro conjuge divorciada divorciado esposa esposo falecida
    falecido genitor genitora maior marido menor mulher residente separada separado solteira solteiro viuva viuvo"
        .split_whitespace()
        .collect()
});

/// Words that many company names share. Alone, after "Aurora Comércio e Serviços" was split, they say nothing.
static COMMON: Words = LazyLock::new(|| {
    "
    administracao comercial comercio construcoes consultoria distribuicao empreendimentos espolio exportacao importacao
    incorporacoes industria industrial logistica participacoes representacoes servico servicos tecnologia transportes"
        .split_whitespace()
        .collect()
});

/// The end of a company name: "Souza & Cia", "Silva & Filhos". Never a name of their own.
const PARTNERS: [&str; 8] = [
    "advogados",
    "associados",
    "cia",
    "companhia",
    "filho",
    "filhos",
    "irmao",
    "irmaos",
];

/// Alone they may be a company. Beside others they say nothing: "polo passivo", "no momento".
const POSSIBLE_NAMES: [&str; 5] = ["polo", "momento", "capaz", "ato", "levantamento"];

/// Short forms for "not applicable", "nothing", "no number". "N&A" is a company.
const NOT_APPLICABLE: [&str; 4] = ["n a", "n d", "n i", "s n"];

/// Up to here a number counts people or stands before one in a list: "1) João", "e outros (3)". A longer one is a name:
/// "99 Tecnologia".
const LAST_LIST_NUMBER: u32 = 50;

pub(super) fn is_list_number(word: &str) -> bool {
    word.len() <= 2 && word.parse().is_ok_and(|number: u32| number <= LAST_LIST_NUMBER)
}

/// Words that name nobody, numbers of a list, "1º" and "xxx".
fn is_filler(word: &str) -> bool {
    NOBODY.contains(word)
        || is_list_number(word.trim_end_matches(['o', 'a']))
        || (word.len() > 1 && word.chars().all(|char| char == 'x'))
}

fn is_article(word: &str) -> bool {
    matches!(
        word,
        "a" | "as" | "o" | "os" | "e" | "ou" | "de" | "da" | "do" | "das" | "dos" | "em" | "no" | "na"
    )
}

/// Whether the text of an opposing party can be compared at all: "-", "Ltda.", "Outros" and "Não informado" cannot.
pub(super) fn names_somebody(text: &str) -> bool {
    is_somebody(text, &normalize_name(text))
}

/// Whether the text ends in "Ltda.", "S.A." or the like, which `name` has no more: "Polo Ltda.", "N&A Ltda.".
fn is_company(text: &str, name: &str) -> bool {
    let words = text.split(|char: char| !char.is_alphanumeric() && !is_combining_mark(char));
    words.filter(|word| !word.is_empty()).count() > name.split(' ').count()
}

/// [`names_somebody`] for a text that is already normalized as `name`.
pub(super) fn is_somebody(text: &str, name: &str) -> bool {
    if !name.is_empty() && (is_company(text, name) || POSSIBLE_NAMES.contains(&name)) {
        return true;
    }
    if name.is_empty() || (NOT_APPLICABLE.contains(&name) && !text.contains('&')) {
        return false;
    }
    let says_nothing = name.split(' ').all(|word| is_filler(word) || is_article(word));
    // "CPF 123.456.789-00" is a number and no name. "123 Milhas" and "99 e outros" are names.
    let is_number = |word: &str| word.bytes().all(|byte| byte.is_ascii_digit());
    let digits = name.bytes().filter(u8::is_ascii_digit).count();
    let is_only_number = digits > 6
        && name
            .split(' ')
            .all(|word| is_number(word) || is_filler(word) || is_article(word));
    if is_only_number {
        return false;
    }
    // "A & O" has only articles, and is a name.
    !says_nothing || !name.split(' ').any(is_filler)
}

fn says_who(word: &str) -> bool {
    !is_filler(word) && !COMMON.contains(word) && !PARTNERS.contains(&word)
}

/// Whether a part of a list says more than the words that many companies share. A similar name is searched only then.
pub(super) fn is_distinctive(name: &str) -> bool {
    let is_word = |word: &str| word.chars().count() > 1 && word.contains(char::is_alphabetic);
    name.split(' ')
        .any(|word| is_word(word) && says_who(word) && !is_article(word))
}

/// Whether the piece beside an "e", which names somebody, is more than a half of "Comércio e Serviços". "C&A" and "99"
/// are.
pub(super) fn stands_alone(name: &str) -> bool {
    let is_shared = |word| COMMON.contains(word) || PARTNERS.contains(&word) || is_article(word);
    !name.split(' ').all(is_shared)
}

/// Whether the piece beside an "&" is only the end of "Souza & Cia".
pub(super) fn is_company_end(name: &str) -> bool {
    name.split(' ').all(|word| PARTNERS.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOBODY_NAMED: &[&str] = &[
        "",
        "-",
        "Ltda.",
        "S/A",
        "Outros",
        "e outros",
        "Réus desconhecidos",
        "N/A",
        "n/a.",
        "N.A.",
        "N/D",
        "S/N",
        "Não informado",
        "NÃO INFORMADA",
        "A definir",
        "Desconhecido",
        "Sem parte contrária",
        "Não há",
        "Em apuração",
        "Não há parte contrária",
        "Não se aplica",
        "Ainda não identificado",
        "A apurar",
        "Nada consta",
        "xxx",
        "???",
        "3",
        "2 réus",
        "1º réu",
        "Segredo de justiça",
        "Parte contrária: não informada",
        "Nenhuma",
        "Polo passivo",
        "CPF 123.456.789-00",
        "CNPJ nº 12.345.678/0001-90",
        "12.345.678/0001-90",
        "Nada no momento",
    ];

    const SOMEBODY: &[&str] = &[
        "Oi S.A.",
        "Comercial Ltda.",
        "C&A",
        "N&A Ltda.",
        "A & O",
        "99",
        "99 Tecnologia Ltda.",
        "Sem Parar",
        "Transportes e Logística S.A.",
        "Justiça Pública",
        "X",
        "1º Ofício de Notas",
        "Definir Consultoria",
        "Polo Ltda.",
        "Polo",
        "123 Milhas",
        "99 e outros",
        "Pendente S.A.",
        "Outros Ltda.",
    ];

    #[test]
    fn a_text_that_only_says_that_nobody_is_known_names_nobody() {
        for nobody in NOBODY_NAMED {
            assert!(!names_somebody(nobody), "{nobody}");
        }
        for somebody in SOMEBODY {
            assert!(names_somebody(somebody), "{somebody}");
        }
    }

    #[test]
    fn similar_names_need_a_word_of_their_own() {
        for common in ["comercio e servicos", "c a", "99", "outros", "souza cia e filhos"] {
            assert_eq!(is_distinctive(common), common.contains("souza"), "{common}");
        }
        assert!(stands_alone("c a") && stands_alone("99 tecnologia") && !stands_alone("servicos"));
        assert!(is_company_end("cia") && !is_company_end("souza cia"));
    }
}
