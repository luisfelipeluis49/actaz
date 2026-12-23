// Fixtures for tests/ui-filing-packages.test.mjs (#212): props shaped like filing_packages/read.rs.

export const ME = 7;
export const OTHER = 8;
export const AUTH = { user: { id: ME, name: 'Ana Souza' }, permissions: ['law.cases.view', 'law.cases.manage'] };
export const FIRM = { id: 1, name: 'Escritório Teste' };
export const STATUSES = [
    ['draft', 'Rascunho'],
    ['ready_for_confirmation', 'Pronto para confirmação'],
    ['confirmed', 'Confirmado'],
    ['filed', 'Protocolado'],
    ['cancelled', 'Cancelado'],
].map(([value, label]) => ({ value, label }));
export const KINDS = [
    { value: 'peticao_inicial', label: 'Petição inicial' },
    { value: 'manifestacao', label: 'Manifestação' },
];
export const ROLES = [
    { value: 'petition', label: 'Petição principal' },
    { value: 'procuracao', label: 'Procuração' },
];
export const CASES = [
    { id: 11, title: 'Silva x Banco', case_number: '0001234-56.2024.8.26.0100', is_sealed: false },
    { id: 12, title: 'Processo sigiloso', case_number: null, is_sealed: true },
];

export const summary = (id, extra = {}) => ({
    id,
    legal_case_id: 11,
    case_title: 'Silva x Banco',
    case_is_sealed: false,
    deadline_id: null,
    title: `Pacote ${id}`,
    cnj_number: '0001234-56.2024.8.26.0100',
    court_code: '8.26',
    court_system: 'esaj',
    court_label: 'e-SAJ',
    petition_kind: 'manifestacao',
    petition_kind_label: 'Manifestação',
    status: 'draft',
    status_label: 'Rascunho',
    preflight_passed: false,
    double_check_required: false,
    double_checked_at: null,
    confirmed_at: null,
    filed_at: null,
    protocol_number: null,
    revision: 1,
    updated_at: '2026-12-19T13:00:00Z',
    ...extra,
});

export const REPORT = {
    passed: true,
    attachment_count: 1,
    total_bytes: 1048576,
    items: [
        { code: 'cnj_valid', label: 'Número CNJ válido', passed: true, required: true, detail: '' },
        {
            code: 'procuracao_check',
            label: 'Procuração anexada',
            passed: false,
            required: false,
            detail: 'Sem procuração.',
        },
    ],
};

export const detail = (extra = {}) => ({
    ...summary(5),
    case_instance: 'first',
    case_instance_label: '1º grau',
    classe_processual: null,
    assunto_processual: null,
    notes: null,
    preflight_report: {},
    created_by_user_id: ME,
    created_by_name: 'Ana Souza',
    confirmed_by_user_id: null,
    confirmed_by_name: null,
    confirmation_sha256: null,
    double_checked_by_user_id: null,
    double_checked_by_name: null,
    filed_by_user_id: null,
    filed_by_name: null,
    protocol_unconfirmed: false,
    filing_proof_id: null,
    receipt_vault_document_id: null,
    receipt_download_url: null,
    created_at: '2026-12-18T12:00:00Z',
    ...extra,
});

export const CONFIRMED = {
    status: 'confirmed',
    status_label: 'Confirmado',
    preflight_passed: true,
    preflight_report: REPORT,
    confirmed_by_user_id: OTHER,
    confirmed_by_name: 'Bruno Lima',
    confirmed_at: '2026-12-19T12:00:00Z',
    confirmation_sha256: 'abcdef0123456789abcdef',
    revision: 4,
};

export const PROFILE = {
    court_code: '8.26',
    court_system: 'esaj',
    court_label: 'e-SAJ',
    max_single_file_bytes: 31457280,
    max_total_bytes: 104857600,
    accepted_petition_mimes: ['application/pdf'],
    accepted_attachment_mimes: ['application/pdf', 'image/jpeg', 'image/png'],
    guidance: ['Petição principal em PDF.'],
};

export const ATTACHMENT = {
    id: 31,
    vault_document_id: 41,
    role: 'petition',
    role_label: 'Petição principal',
    position: 1,
    label: 'Petição assinada',
    document_sha256: '0123456789abcdef0123456789abcdef',
    size_bytes: 1048576,
    mime_type: 'application/pdf',
    created_at: '2026-12-19T12:00:00Z',
};

export const DOCS = [
    { id: 41, title: 'Petição assinada', kind: 'peticao', mime_type: 'application/pdf', size_bytes: 1048576 },
];
