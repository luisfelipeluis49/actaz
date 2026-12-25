// Invented props of the page with the tax settings, as an administrator of a firm in Lucro Presumido sees it.
import { invoicingProps } from './invoicing-props.mjs';

const FISCAL = {
    regime: 'lucro_presumido',
    legal_form: 'sociedade',
    tax_regime: 'lucro_presumido',
    revenue_recognition: 'competencia',
    iss_fixo: false,
    iss_rate_bps: 500,
    reg_ap_ibscbs_sn: null,
    ibscbs_reduction: null,
};

const PROFILE = {
    revision: 1,
    simples_annex: 'IV',
    rbt12_override_cents: null,
    rbt12_override_month: null,
    iss_fixed_per_professional_cents: '0',
    iss_professionals_count: 1,
    presumption_bps: 3200,
    irpj_bps: 1500,
    irpj_additional_bps: 1000,
    irpj_additional_threshold_cents: '2000000',
    csll_bps: 900,
    das_due_day: 20,
    darf_due_day: 25,
    iss_due_day: 10,
};

export function taxSettingsProps({ fiscal, iss, nfse, nfse_settings, ...overrides } = {}) {
    const settings = { ...invoicingProps().nfse_settings, ...nfse_settings };
    return {
        firm: { name: 'Escritório' },
        can_manage_finance: true,
        can_manage_profile: true,
        can_see_report: true,
        is_admin: true,
        fiscal: { ...FISCAL, ...fiscal },
        profile: PROFILE,
        iss: { settings: { iss_rate_bps: 500, iss_withheld: false, iss_fixo: false }, rate_options: [], ...iss },
        nfse: nfse !== null && {
            settings,
            route: { kind: 'unsupported', reason: 'Informe o código IBGE.' },
            cert_custody_enabled: false,
            certificates: [],
            rules_start: '2027-03-01',
            production_notice: null,
            ...nfse,
        },
        ...overrides,
    };
}
