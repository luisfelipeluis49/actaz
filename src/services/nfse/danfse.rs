//! Local DANFSe HTML renderer conforming to NT 008 v1.03.01 (2026-12-15) (#439, ADR 0086).
//!
//! Because the official ADN DANFSe PDF API was suspended on 2026-08-03 (NT 008 §1), ActaZ renders
//! a self-contained HTML document via `render_danfse_html` ready for `#440` (`src/services/pdf`)
//! to convert to a downloadable PDF.

use crate::support::br_documents::format_cnpj;
use crate::support::money::Money;

use super::provider::NfseEnvironment;
use super::xml::escape_xml;

/// All fields rendered onto the printable DANFSe document.
#[derive(Clone, Debug)]
pub struct DanfseView {
    pub environment: NfseEnvironment,
    pub status: String,
    pub nfse_number: String,
    pub access_key: String,
    pub dps_id: String,
    pub issued_on_br: String,
    pub competence_br: String,
    pub issuer_name: String,
    pub issuer_cnpj: String,
    pub issuer_im: Option<String>,
    pub municipality_ibge: String,
    pub taker_name: String,
    pub taker_document: String,
    pub service_code: String,
    pub service_description: String,
    pub gross_cents: i64,
    pub iss_cents: i64,
    pub irrf_cents: i64,
    pub csrf_cents: i64,
    pub net_cents: i64,
    pub tax_regime_label: String,
    pub iss_fixo: bool,
}

/// Renders a self-contained HTML5 DANFSe document ready for browser print or `#440` (`src/services/pdf`).
pub fn render_danfse_html(view: &DanfseView) -> String {
    let header = render_header_and_banners(view);
    let parties = render_parties_section(view);
    let service = render_service_and_totals(view);
    format!(
        "<!DOCTYPE html><html lang=\"pt-BR\"><head><meta charset=\"UTF-8\">\
<title>DANFSe nº {num}</title>{css}</head><body><main class=\"sheet\">\
{header}{parties}{service}\
<footer><p>Informações complementares: valores aproximados de tributos conforme Lei nº 12.741/2012 e Decreto nº 8.264/2014 (indTotTrib=0).</p></footer>\
</main></body></html>",
        num = escape_xml(&view.nfse_number),
        css = DANFSE_STYLE,
    )
}

fn render_header_and_banners(view: &DanfseView) -> String {
    let homol_banner = if view.environment == NfseEnvironment::Homologacao {
        "<p class=\"banner banner-warn\">NFS-e SEM VALIDADE JURÍDICA — Emitida em ambiente de Produção Restrita (Homologação)</p>"
    } else {
        ""
    };
    let cancel_banner = if view.status == "cancelada" {
        "<p class=\"banner banner-danger\">DOCUMENTO CANCELADO NA AUTORIDADE FISCAL</p>"
    } else {
        ""
    };
    format!(
        "<header class=\"hdr\"><div><h1>DANFSe — Documento Auxiliar da NFS-e</h1>\
<p class=\"sub\">Padrão Nacional (NT SE/CGNFS-e nº 008 v1.03.01)</p></div>\
<div class=\"num-box\"><span>Número</span><strong>{num}</strong></div></header>\
{homol_banner}{cancel_banner}\
<section class=\"grid\"><dl>\
<div><dt>Chave de acesso</dt><dd class=\"mono\">{key}</dd></div>\
<div><dt>Identificador DPS</dt><dd class=\"mono\">{dps}</dd></div>\
<div><dt>Data de emissão</dt><dd>{issued}</dd></div>\
<div><dt>Competência</dt><dd>{comp}</dd></div>\
</dl></section>",
        num = escape_xml(&view.nfse_number),
        key = escape_xml(&view.access_key),
        dps = escape_xml(&view.dps_id),
        issued = escape_xml(&view.issued_on_br),
        comp = escape_xml(&view.competence_br),
    )
}

fn render_parties_section(view: &DanfseView) -> String {
    let iss_note = if view.iss_fixo {
        "Sociedade de Profissionais — ISS fixo (sem retenção na fonte)"
    } else {
        "Tributação municipal padrão"
    };
    format!(
        "<section><h2>Prestador de serviços</h2><dl class=\"two\">\
<div><dt>Razão social</dt><dd>{iname}</dd></div>\
<div><dt>CNPJ</dt><dd>{icnpj}</dd></div>\
<div><dt>Inscrição Municipal</dt><dd>{iim}</dd></div>\
<div><dt>Município (IBGE)</dt><dd>{ibge}</dd></div>\
<div><dt>Regime tributário</dt><dd>{regime}</dd></div>\
<div><dt>ISSQN</dt><dd>{iss_note}</dd></div>\
</dl></section>\
<section><h2>Tomador de serviços</h2><dl class=\"two\">\
<div><dt>Nome / Razão social</dt><dd>{tname}</dd></div>\
<div><dt>CPF / CNPJ</dt><dd>{tdoc}</dd></div>\
</dl></section>",
        iname = escape_xml(&view.issuer_name),
        icnpj = escape_xml(&format_cnpj(&view.issuer_cnpj)),
        iim = escape_xml(view.issuer_im.as_deref().unwrap_or("—")),
        ibge = escape_xml(&view.municipality_ibge),
        regime = escape_xml(&view.tax_regime_label),
        tname = escape_xml(&view.taker_name),
        tdoc = escape_xml(&view.taker_document),
    )
}

fn render_service_and_totals(view: &DanfseView) -> String {
    format!(
        "<section><h2>Serviço prestado</h2>\
<p><strong>Código de tributação nacional:</strong> {scode}</p>\
<p class=\"desc\">{sdesc}</p></section>\
<section><h2>Valores e tributos</h2><dl class=\"money\">\
<div><dt>Valor dos serviços (honorários)</dt><dd>{gross}</dd></div>\
<div><dt>ISS retido</dt><dd>{iss}</dd></div>\
<div><dt>IRRF retido</dt><dd>{irrf}</dd></div>\
<div><dt>CSRF (PIS/COFINS/CSLL)</dt><dd>{csrf}</dd></div>\
<div class=\"total\"><dt>Valor líquido da NFS-e</dt><dd>{net}</dd></div>\
</dl></section>",
        scode = escape_xml(&view.service_code),
        sdesc = escape_xml(&view.service_description),
        gross = escape_xml(&Money::brl(view.gross_cents).format_pt_br()),
        iss = escape_xml(&Money::brl(view.iss_cents).format_pt_br()),
        irrf = escape_xml(&Money::brl(view.irrf_cents).format_pt_br()),
        csrf = escape_xml(&Money::brl(view.csrf_cents).format_pt_br()),
        net = escape_xml(&Money::brl(view.net_cents).format_pt_br()),
    )
}

const DANFSE_STYLE: &str = "<style>\
body{font-family:system-ui,-apple-system,sans-serif;color:#111;background:#fff;margin:0;padding:24px;font-size:13px}\
.sheet{max-width:780px;margin:0 auto;border:1px solid #222;padding:20px}\
.hdr{display:flex;justify-content:space-between;align-items:center;border-bottom:2px solid #111;padding-bottom:12px;margin-bottom:12px}\
h1{font-size:18px;margin:0}h2{font-size:13px;text-transform:uppercase;letter-spacing:.04em;border-bottom:1px solid #ccc;padding-bottom:4px;margin:16px 0 8px}\
.sub{margin:4px 0 0;color:#444;font-size:12px}.num-box{border:1px solid #111;padding:6px 12px;text-align:right}\
.num-box span{display:block;font-size:11px;color:#444}.num-box strong{font-size:16px}\
.banner{padding:8px 12px;font-weight:700;text-align:center;margin:10px 0;border:1px solid}\
.banner-warn{background:#fff8db;border-color:#b58105;color:#5c3c00}\
.banner-danger{background:#ffe5e5;border-color:#a61b1b;color:#7a0c0c}\
dl{margin:0;display:grid;gap:8px}.two{grid-template-columns:1fr 1fr}.money div{display:flex;justify-content:space-between;border-bottom:1px dotted #ddd;padding:3px 0}\
.total{font-weight:700;font-size:14px;border-top:1px solid #111;padding-top:6px}\
dt{font-size:11px;color:#555}dd{margin:2px 0 0;font-weight:600}.mono{font-family:ui-monospace,monospace;word-break:break-all;font-size:12px}\
.desc{white-space:pre-wrap;background:#fafafa;border:1px solid #e5e5e5;padding:10px}\
footer{margin-top:18px;border-top:1px solid #ccc;padding-top:8px;font-size:11px;color:#555}\
</style>";
