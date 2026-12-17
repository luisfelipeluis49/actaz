use laravel::prelude::*;

mod charge;
mod connection;
mod helpers;
mod index;
use charge::*;
use connection::*;
use helpers::*;
use index::*;

pub(super) const PATH: &str = "/erp/financeiro/cobrancas";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.post("/erp/financeiro/cobrancas/conexao", connect);
    route.post("/erp/financeiro/cobrancas/conexao/{id}/validacao", validate_connection);
    route.put("/erp/financeiro/cobrancas/conexao/{id}/credenciais", rotate_credentials);
    route.post("/erp/financeiro/cobrancas/conexao/{id}/token", regenerate_webhook_token);
    route.post("/erp/financeiro/cobrancas/conexao/{id}/desconexao", disconnect);
    route.put("/erp/financeiro/cobrancas/conexao/{id}/conta", update_account);
    route.post("/erp/financeiro/cobrancas/liberacao-boleto", record_boleto_confirmation);
    route.get("/erp/financeiro/cobrancas/segredo/{id}", show_secret_reveal);
    route.post(
        "/erp/financeiro/cobrancas/documentos/{contact_id}",
        store_payer_document,
    );
    route.post("/erp/financeiro/titulos/{title_id}/cobrancas", create_charge);
    route.post("/erp/financeiro/cobrancas/{id}/cancelamento", cancel_charge);
}
