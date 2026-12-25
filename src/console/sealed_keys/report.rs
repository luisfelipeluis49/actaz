use laravel::console::Console;

use crate::support::key_rotation::{Fault, Skipped};

/// How many IDs of one table the command prints. A second run shows the next ones once these are repaired.
const MAX_PRINTED_IDS: usize = 200;

/// Tables, counts and IDs. Never a stored value.
pub fn print(console: &mut Console, skipped: &Skipped) {
    if skipped.is_empty() {
        return;
    }
    for ((table, fault), values) in skipped {
        let ids: Vec<&str> = values.ids().take(MAX_PRINTED_IDS).collect();
        let more = values.ids().len() - ids.len();
        let rest = if more > 0 {
            format!(" e mais {more}")
        } else {
            String::new()
        };
        console.line(format!(
            "{table}: {} {}, registros {}{rest}",
            values.total(),
            what_is_wrong(*fault),
            ids.join(", ")
        ));
    }
    console.error(what_to_do(skipped));
}

pub fn total(skipped: &Skipped) -> u64 {
    skipped.values().map(|values| values.total()).sum()
}

fn what_is_wrong(fault: Fault) -> &'static str {
    match fault {
        Fault::Unreadable => "ilegíveis",
        Fault::Unindexed => "recriptografados, mas sem formato conhecido para recalcular o índice",
        Fault::Duplicate => "recriptografados, mas com índice que outro registro já tem",
        Fault::OutsideVault => "arquivos ainda fora do Cofre",
    }
}

fn what_to_do(skipped: &Skipped) -> String {
    let count = |faults: &[Fault]| -> u64 {
        let of_these = skipped.iter().filter(|((_, fault), _)| faults.contains(fault));
        of_these.map(|(_, values)| values.total()).sum()
    };
    let mut text = String::new();
    let unreadable = count(&[Fault::Unreadable]);
    if unreadable > 0 {
        text += &format!(
            "{unreadable} valores não puderam ser lidos com APP_KEY nem com APP_PREVIOUS_KEYS e ficaram como estavam. "
        );
    }
    let old_index = count(&[Fault::Unindexed, Fault::Duplicate]);
    if old_index > 0 {
        text += &format!("{old_index} textos estão na chave nova, mas o índice de busca deles ainda é o antigo. ");
    }
    let files = count(&[Fault::OutsideVault]);
    if files > 0 {
        text += &format!(
            "{files} arquivos de comprovantes só abrem com a chave com que foram gravados: rode vault:migrate-filing-proofs. "
        );
    }
    text + "Mantenha a chave antiga em APP_PREVIOUS_KEYS, corrija os registros listados e rode o comando de novo. \
            Para o que está perdido de vez, use --accept-lost <tabela>:<registro>."
}
