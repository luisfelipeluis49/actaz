/** pt-BR strings and formatters of the assisted court-filing screens (#212, ADR 0079). */
import type { BadgeTone } from '../components/ui';

export const FILING_BASE = '/erp/juridico/peticionamento';

export const filingStatusTones: Record<string, BadgeTone> = {
    draft: 'neutral',
    ready_for_confirmation: 'info',
    confirmed: 'gold',
    submitting: 'info',
    filed: 'success',
    handoff_required: 'warning',
    cancelled: 'danger',
};

export const filingStatusLabels: Record<string, string> = {
    draft: 'Rascunho',
    ready_for_confirmation: 'Pronto para confirmação',
    confirmed: 'Confirmado',
    submitting: 'Protocolando',
    filed: 'Protocolado',
    handoff_required: 'Ação manual necessária',
    cancelled: 'Cancelado',
};

export const attemptStatusLabels: Record<string, string> = {
    submitted: 'Protocolado',
    failed: 'Falhou',
    handoff_required: 'Ação manual necessária',
};

export const filingText = {
    navLabel: 'Peticionamento',
    pageTitle: 'Peticionamento assistido',
    intro: 'Monte o pacote da petição, faça a pré-checagem do tribunal, confirme e registre o protocolo com o comprovante. Nada é protocolado sem confirmação humana.',
    backToList: 'Voltar ao peticionamento',
    openCase: 'Abrir processo',
    sealed: 'Segredo de justiça',
    unknown: '—',
    ackRequired: 'Marque a declaração de revisão antes de confirmar o pacote.',
    filters: {
        legend: 'Filtrar pacotes',
        status: 'Situação',
        case: 'Processo',
        allStatuses: 'Todas as situações',
        allCases: 'Todos os processos',
        apply: 'Filtrar',
        clear: 'Limpar filtros',
    },
    table: {
        caption: 'Pacotes de peticionamento',
        title: 'Pacote',
        court: 'Tribunal',
        kind: 'Tipo de petição',
        status: 'Situação',
        preflight: 'Pré-checagem',
        doubleCheck: 'Conferência 2ª pessoa',
        protocol: 'Protocolo',
        actions: 'Ações',
        open: 'Abrir',
        empty: 'Nenhum pacote de peticionamento encontrado.',
        preflightOk: 'Aprovada',
        preflightPending: 'Pendente',
        doubleNotRequired: 'Não exigida',
        doubleDone: 'Concluída',
        doublePending: 'Aguardando',
        unconfirmedProtocol: 'não confirmado',
    },
    create: {
        open: 'Novo pacote de petição',
        title: 'Novo pacote de petição',
        description: 'O pacote nasce em rascunho. Depois você anexa os documentos do Cofre e executa a pré-checagem.',
        case: 'Processo',
        chooseCase: 'Selecione o processo…',
        packageTitle: 'Título do pacote',
        kind: 'Tipo de petição',
        chooseKind: 'Selecione o tipo…',
        cnj: 'Número CNJ',
        cnjHint: 'Deixe em branco para usar o número do processo.',
        classe: 'Classe processual',
        assunto: 'Assunto processual',
        notes: 'Observações internas',
        doubleCheck: 'Exigir conferência em 2ª pessoa antes do protocolo',
        submit: 'Criar pacote',
        cancel: 'Cancelar',
    },
    steps: {
        label: 'Etapas do peticionamento',
        draft: 'Rascunho',
        preflight: 'Pré-checagem',
        confirmation: 'Confirmação humana',
        doubleCheck: 'Conferência em 2ª pessoa',
        filing: 'Protocolo & Comprovante',
        done: 'concluída',
        current: 'etapa atual',
        pending: 'pendente',
    },
    court: {
        title: 'Tribunal e pré-checagem',
        identified: 'Tribunal identificado',
        system: 'Sistema',
        code: 'Código',
        cnj: 'Número CNJ',
        kind: 'Tipo de petição',
        maxFile: 'Limite por arquivo',
        maxTotal: 'Limite do pacote',
        petitionMimes: 'Formatos da petição',
        attachmentMimes: 'Formatos dos anexos',
        guidance: 'Orientações do tribunal',
        deadline: 'Prazo vinculado',
        deadlineNote: (article?: string) =>
            `Datas calculadas pelo motor determinístico de prazos${article ? ` (${article})` : ''}; exibidas apenas para consulta.`,
        deadlineCancelled: 'Este prazo foi cancelado: o protocolo não será registrado nele.',
        fatal: 'Prazo fatal',
        soft: 'Prazo interno',
        noDeadline: 'Nenhum prazo vinculado a este pacote.',
        checklist: 'Checklist de pré-checagem',
        notRun: 'A pré-checagem ainda não foi executada.',
        passed: 'Pré-checagem aprovada',
        failed: 'Pré-checagem com pendências',
        itemOk: 'OK',
        itemFail: 'Pendente',
        optional: 'recomendado',
        totals: (count: number, size: string) => `${count} anexo(s), ${size} no total.`,
        run: 'Executar pré-checagem',
        rerunHint: 'Executar de novo desfaz a confirmação e a conferência já registradas.',
    },
    attachments: {
        title: 'Índice de anexos',
        description: 'Documentos do Cofre na ordem em que serão protocolados.',
        caption: 'Anexos do pacote',
        position: 'Ordem',
        role: 'Papel',
        label: 'Documento',
        sha: 'SHA-256',
        size: 'Tamanho',
        mime: 'Formato',
        actions: 'Ações',
        remove: 'Remover',
        removeConfirm: 'Remover este anexo do pacote?',
        removeConfirmDetail: 'A confirmação já registrada será desfeita.',
        empty: 'Nenhum documento anexado.',
        addTitle: 'Anexar documento do Cofre',
        document: 'Documento do Cofre',
        chooseDocument: 'Selecione o documento…',
        chooseRole: 'Selecione o papel…',
        customLabel: 'Rótulo no índice (opcional)',
        noDocuments: 'Nenhum documento disponível no Cofre para este processo.',
        submit: 'Anexar',
        invalidates: 'Alterar os anexos desfaz a confirmação e exige nova pré-checagem.',
    },
    confirmation: {
        title: 'Confirmação humana',
        description:
            'Agentes e o sistema apenas preparam o pacote: o protocolo só segue com a sua confirmação expressa.',
        acknowledge:
            'Declaro que revisei a petição, os anexos, o número CNJ e o tribunal de destino e autorizo este protocolo',
        requireDouble: 'Exigir conferência em 2ª pessoa',
        requireDoubleLocked: 'A conferência em 2ª pessoa já é exigida para este pacote e não pode ser dispensada.',
        submit: 'Confirmar pacote',
        needsPreflight: 'Execute e aprove a pré-checagem antes de confirmar o pacote.',
        handoff:
            'O protocolo não teve confirmação conclusiva ou exigiu ação manual: confira no tribunal antes de protocolar de novo. Se o protocolo já constar nos autos, registre o número e o comprovante abaixo.',
        handoffNoForm:
            'O protocolo não teve confirmação conclusiva ou exigiu ação manual: confira no tribunal antes de protocolar de novo.',
        confirmedBy: 'Confirmado por',
        confirmedAt: 'Confirmado em',
        manifest: 'Manifesto (SHA-256)',
        targetCourt: 'Tribunal de destino',
        targetInstance: 'Instância',
        courtCheckedBy: 'Conferência no tribunal por',
        courtCheckedAt: 'Conferido em',
        courtCheckReason: 'Justificativa do descarte',
        caseUnresolvedHandoff:
            'Este processo possui outro pacote com envio inconclusivo ainda sem conferência no tribunal. Confira no tribunal antes de protocolar de novo e regularize o pacote anterior antes de confirmar.',
        openUnresolvedPackage: 'Abrir pacote pendente',
    },
    doubleCheck: {
        title: 'Conferência em 2ª pessoa',
        description: 'Segregação de funções: quem confirmou o pacote não pode aprovar a própria conferência.',
        approve: 'Aprovar conferência (2ª pessoa)',
        selfBlocked:
            'Você confirmou este pacote. A conferência precisa ser aprovada por outro advogado com permissão de dupla checagem.',
        waiting: 'Aguardando a conferência por outro advogado com permissão de dupla checagem.',
        doneBy: 'Conferido por',
        doneAt: 'Conferido em',
    },
    receipt: {
        fileRequired: 'Anexe o comprovante de protocolo.',
        title: 'Protocolo e comprovante',
        description:
            'Protocole a petição no portal do tribunal e registre aqui o número e o comprovante. O arquivo vai para o Cofre.',
        descriptionNoForm:
            'Após a confirmação do pacote, protocolo e comprovante são registrados nesta seção para arquivamento no Cofre.',
        handoffDescription:
            'Confira no tribunal antes de protocolar de novo. Se o protocolo já constar nos autos, informe o número e anexe o comprovante abaixo para arquivá-los no Cofre.',
        handoffDescriptionNoForm: 'Confira no tribunal antes de protocolar de novo.',
        submittingDescription:
            'Envio em andamento. Esta página atualiza automaticamente; se o envio travar, o status será atualizado em até cerca de 5 minutos. Confira no tribunal antes de protocolar de novo.',
        savedProtocolNotice: (protocol: string, hasReceiptForm: boolean, secondary?: string | null) => {
            const nums = secondary ? `${protocol} e ${secondary}` : protocol;
            return hasReceiptForm
                ? `O tribunal retornou o protocolo ${nums}, mas o registro automático não foi concluído. Confira no tribunal antes de protocolar de novo e anexe o comprovante abaixo.`
                : `O tribunal retornou o protocolo ${nums}, mas o registro automático não foi concluído. Confira no tribunal antes de protocolar de novo.`;
        },
        unconfirmedProtocolNotice: (protocol: string, hasReceiptForm: boolean, secondary?: string | null) => {
            const label = secondary ? `os números ${protocol} e ${secondary}` : `o número ${protocol}`;
            return hasReceiptForm
                ? `A resposta do tribunal foi inconclusiva e citou ${label} (não confirmado). Confira nos autos: se houve protocolo, informe o número efetivo encontrado no tribunal e anexe o comprovante abaixo; se não constar, registre a conferência no tribunal com justificativa.`
                : `A resposta do tribunal foi inconclusiva e citou ${label} (não confirmado). Confira nos autos antes de protocolar de novo.`;
        },
        otherNumbersNotice: (numbers: string[]) =>
            numbers.length === 1
                ? `O tribunal também respondeu com o número ${numbers[0]}, diferente do registrado neste pacote. Confira nos autos se a petição foi protocolada mais de uma vez.`
                : `O tribunal também respondeu com os números ${numbers.join(', ')}, diferentes do registrado neste pacote. Confira nos autos se a petição foi protocolada mais de uma vez.`,
        /** No number is registered: the lawyer checked the court and discarded that attempt. */
        discardedNumbersNotice: (numbers: string[]) =>
            numbers.length === 1
                ? `Em uma tentativa anterior, o tribunal respondeu com o número ${numbers[0]}. Este pacote não tem número registrado. Confira esse número nos autos antes de enviar ou registrar o protocolo.`
                : `Em tentativas anteriores, o tribunal respondeu com os números ${numbers.join(', ')}. Este pacote não tem número registrado. Confira esses números nos autos antes de enviar ou registrar o protocolo.`,
        protocolNumber: 'Número do protocolo',
        filedAt: 'Data e hora do protocolo',
        filedAtHint:
            'Horário de Brasília, como consta no comprovante. Em branco, usa o horário que o tribunal informou para este número ou, se não houver, o de agora.',
        filedAtCourtHint: 'Horário de Brasília, informado pelo tribunal na resposta ao envio.',
        file: 'Comprovante de protocolo',
        fileHint: 'PDF, JPG ou PNG, até 5 MB.',
        submit: 'Registrar protocolo',
        waitingDouble: 'O protocolo fica disponível depois da conferência em 2ª pessoa.',
        reviewerBlocked: 'Quem aprovou a conferência não pode registrar o protocolo deste pacote.',
        filedTitle: 'Protocolo registrado',
        filedBy: 'Registrado por',
        download: 'Baixar comprovante',
    },
    attempts: {
        title: 'Trilha de auditoria',
        caption: 'Tentativas de protocolo',
        when: 'Data',
        channel: 'Canal',
        actor: 'Responsável',
        status: 'Resultado',
        error: 'Código de erro',
        courtNumbers: 'Número dado pelo tribunal',
        courtTime: (when: string) => `Recebido pelo tribunal em ${when}`,
        receipt: 'Comprovante (SHA-256)',
        empty: 'Nenhuma tentativa de protocolo registrada.',
        manual: 'Manual (portal do tribunal)',
        system: 'Recuperação automática (sistema)',
    },
    cancel: {
        open: 'Cancelar pacote',
        title: 'Cancelar pacote de peticionamento',
        description: 'O pacote fica encerrado e não aceita novas alterações. Os anexos continuam no Cofre.',
        confirm: 'Cancelar pacote',
        keep: 'Manter pacote',
    },
    dossier: {
        title: 'Peticionamento assistido',
        empty: 'Nenhum pacote de petição para este processo.',
        viewAll: 'Ver todos os pacotes',
        caption: 'Pacotes de peticionamento do processo',
    },
};

/** Court systems as lawyers know them; the server sends the codes (`court_filing/checklist.rs`). */
const courtSystemLabels: Record<string, string> = {
    pje: 'PJe',
    esaj: 'e-SAJ',
    eproc: 'eproc',
    projudi: 'Projudi',
    stf: 'Portal STF',
    stj: 'Portal STJ',
    other: 'Portal do Tribunal',
};

export function courtSystemLabel(system: string): string {
    return courtSystemLabels[system] ?? system;
}

export function statusLabel(status: string, fallback?: string): string {
    return fallback || filingStatusLabels[status] || status;
}

export function statusTone(status: string): BadgeTone {
    return filingStatusTones[status] ?? 'neutral';
}

/** Timestamp in pt-BR, America/Sao_Paulo: `dd/MM/yyyy HH:mm`. */
/** An instant as the value of a `datetime-local` field, in the time of Brasília. */
export function toBrasiliaInput(value: string | null | undefined): string {
    const match = /^(\d{2})\/(\d{2})\/(\d{4}) (\d{2}:\d{2})$/.exec(formatDateTime(value));
    return match ? `${match[3]}-${match[2]}-${match[1]}T${match[4]}` : '';
}

export function formatDateTime(value: string | null | undefined): string {
    if (!value) return filingText.unknown;
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return value;
    const parts = new Intl.DateTimeFormat('pt-BR', {
        timeZone: 'America/Sao_Paulo',
        day: '2-digit',
        month: '2-digit',
        year: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
        hourCycle: 'h23',
    }).formatToParts(date);
    const get = (type: string) => parts.find((p) => p.type === type)?.value ?? '';
    return `${get('day')}/${get('month')}/${get('year')} ${get('hour')}:${get('minute')}`;
}

/** Civil date `YYYY-MM-DD` as `dd/MM/yyyy`, never shifted by a timezone. */
export function formatCivilDate(value: string | null | undefined): string {
    const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(value ?? '');
    return match ? `${match[3]}/${match[2]}/${match[1]}` : (value ?? filingText.unknown);
}

export function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    const units = ['KB', 'MB', 'GB'];
    let value = bytes / 1024;
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
        value /= 1024;
        unit += 1;
    }
    return `${value.toLocaleString('pt-BR', { maximumFractionDigits: 1 })} ${units[unit]}`;
}

export function shortSha(sha: string | null | undefined): string {
    return sha ? sha.slice(0, 12) : filingText.unknown;
}

const MIME_LABELS: Record<string, string> = {
    'application/pdf': 'PDF',
    'image/jpeg': 'JPEG',
    'image/png': 'PNG',
};

export function mimeLabel(mime: string): string {
    return MIME_LABELS[mime] ?? mime;
}

const ATTEMPT_ERROR_LABELS: Record<string, string> = {
    submitting_stalled_timeout: 'Envio interrompido por tempo excedido',
    submit_timeout: 'Tempo esgotado aguardando resposta do tribunal',
    timeout_after_submit: 'Tempo esgotado após o envio ao tribunal',
    connection_lost_after_submit: 'Conexão perdida após o envio ao tribunal',
    unreadable_court_reply: 'Resposta do tribunal ilegível',
    court_reply_too_large: 'Resposta do tribunal acima do limite',
    missing_protocol_number: 'Tribunal respondeu sem número de protocolo',
    protocol_encrypt_failed: 'Falha ao proteger o número de protocolo',
    invalid_court_timestamp: 'Data do protocolo retornada pelo tribunal inválida',
    receipt_storage_failed_after_submit: 'Protocolo recebido, mas falhou ao salvar o comprovante',
    finalize_filed_failed_after_submit: 'Protocolo recebido, mas falhou ao concluir o registro',
    late_reply_after_sweep: 'Resposta tardia do tribunal registrada para conferência',
    answer_recorded_late: 'Resposta do tribunal registrada com atraso, após falha no banco de dados',
    preparation_timeout: 'Preparação do envio demorou demais; nada foi enviado',
    claim_lost_before_send: 'Pacote alterado durante a preparação; nada foi enviado',
    claim_check_failed: 'Estado do pacote não confirmado; nada foi enviado',
    late_reply_on_filed_package: 'Resposta tardia com outro protocolo em pacote já protocolado',
    late_reply_confirmed_filed_protocol: 'Tribunal confirmou tardiamente o protocolo já registrado',
    captcha_or_block: 'Bloqueio ou CAPTCHA no portal do tribunal',
    court_rate_limited: 'Limite de envios ao tribunal atingido',
    channel_disabled: 'Canal de protocolo desabilitado',
    unsupported_court_endpoint: 'Tribunal sem endpoint MNI homologado',
    unverified_court_endpoint: 'Endpoint do tribunal não verificado',
    missing_active_credential: 'Nenhum certificado ativo disponível',
    unsupported_credential_kind: 'Tipo de certificado não suportado neste canal',
    missing_cloud_credential_ref: 'Credencial A3 em nuvem sem referência cadastrada',
    credential_decrypt_failed: 'Falha ao ler o certificado no cofre',
    audit_log_failed: 'Falha ao registrar trilha de auditoria',
    cloud_a3_unconfigured: 'Certificado A3 em nuvem não disponível',
    mni_soap_fault: 'Erro retornado pelo serviço MNI do tribunal',
    mni_rejected_by_court: 'Tribunal recusou a manifestação no serviço MNI',
    unrecognized_court_status: 'Resposta do tribunal sem confirmação clara do resultado',
    mni_http_server_error: 'Erro interno retornado pelo servidor do tribunal',
    mni_http_client_error: 'Requisição recusada pelo servidor do tribunal',
    mni_auth_rejected: 'Autenticação recusada pelo tribunal',
    missing_court_receipt: 'Protocolo recebido, mas o comprovante retornado é inválido ou ausente',
    initial_petition_unsupported: 'Petição inicial não suportada no protocolo automatizado',
    instance_unknown: 'Instância do processo não informada',
    instance_unsupported: 'Tribunal sem endpoint MNI para a instância deste processo',
    case_on_appeal: 'Processo em grau recursal sem endpoint MNI homologado',
    firm_a1_custody_disabled: 'Custódia de certificado A1 desabilitada para o escritório',
    missing_main_petition: 'Pacote sem petição principal anexada',
    case_secrecy_changed: 'Sigilo do processo alterado durante a preparação; nada foi enviado',
    attachment_missing_from_vault: 'Documento do pacote ausente do Cofre; nada foi enviado',
    certificate_cpf_mismatch: 'Certificado de outro CPF; nada foi enviado',
    certificate_cpf_not_recorded: 'CPF do titular não registrado no escritório; nada foi enviado',
    attachment_secrecy_changed: 'Nível de sigilo de anexo alterado após a confirmação',
    missing_receipt: 'Comprovante de protocolo ausente',
    invalid_protocol_number: 'Número de protocolo inválido',
    invalid_receipt_size: 'Comprovante acima do tamanho permitido',
    invalid_receipt_mime: 'Formato de comprovante não suportado',
    attachment_hash_mismatch: 'Anexo divergiu do hash confirmado',
    a1_wrong_pin: 'Senha do certificado A1 incorreta',
    a1_certificate_expired: 'Certificado A1 expirado',
    a1_certificate_not_yet_valid: 'Certificado A1 ainda não vigente',
    a1_cnpj_not_allowed: 'Certificado de pessoa jurídica (e-CNPJ) não aceito',
    a1_not_icp_brasil: 'Certificado não pertence à cadeia ICP-Brasil',
    a1_several_private_keys: 'Arquivo do certificado A1 com mais de uma chave privada',
    a1_missing_mac: 'Arquivo do certificado A1 sem verificação de integridade por senha',
    a1_pbes2_triple_des: 'Arquivo do certificado A1 com criptografia 3DES não aceita',
    a1_sign_failed: 'Falha ao assinar documento com certificado A1',
    invalid_a1_certificate: 'Certificado A1 inválido',
    invalid_mtls_identity: 'Falha ao montar identidade mTLS do certificado',
    court_connection_failed: 'Não foi possível conectar ao servidor do tribunal (nada foi enviado)',
    court_dns_failed: 'Falha na resolução de endereço do tribunal (nada foi enviado)',
    court_tls_handshake_failed: 'Falha na negociação TLS com o tribunal (nada foi enviado)',
    certificate_reader_busy: 'Leitor de certificados ocupado (nada foi enviado)',
    mni_server_busy: 'Limite temporário de envios grandes atingido (nada foi enviado)',
};

export function attemptErrorLabel(code: string | null | undefined): string {
    if (!code) return filingText.unknown;
    return ATTEMPT_ERROR_LABELS[code] ?? `Erro no protocolo (${code})`;
}

export function channelLabel(channel: string): string {
    if (channel === 'manual') return filingText.attempts.manual;
    if (channel === 'system') return filingText.attempts.system;
    if (channel === 'pje_mni') return 'PJe MNI 2.2.2';
    return channel;
}

/** Shown when an attempt ended and the database refused to record how (#457). */
export const answerNotSavedText = {
    withNumber: {
        title: 'Anote o número do protocolo',
        lead: 'O tribunal respondeu com um número, mas o ActaZ não conseguiu salvá-lo agora. Anote-o antes de sair desta página.',
        next: 'A petição pode ter sido protocolada. Confira nos autos antes de enviar novamente. O ActaZ tenta registrar o número no pacote nos próximos minutos; se ele não aparecer lá, registre o número e o comprovante manualmente.',
        open: 'Já anotei, abrir o pacote',
    },
    onlyHere: {
        title: 'Anote o número do protocolo',
        lead: 'O tribunal respondeu com um número, mas o ActaZ não conseguiu salvá-lo. Ele aparece só nesta página: anote-o antes de sair.',
        next: 'A petição pode ter sido protocolada. Confira nos autos antes de enviar novamente. Se ela constar, registre o número e o comprovante no pacote.',
        open: 'Já anotei, abrir o pacote',
    },
    withoutNumber: {
        title: 'Confira o envio no tribunal',
        lead: 'O envio terminou sem um número de protocolo, e o ActaZ não conseguiu registrar o resultado.',
        next: 'A petição pode ter sido protocolada. Confira nos autos antes de enviar novamente.',
        open: 'Abrir o pacote',
    },
    notSent: {
        title: 'Nada foi enviado ao tribunal',
        lead: 'O envio parou antes de sair do ActaZ, e o resultado não pôde ser registrado.',
        next: 'O pacote pode aparecer como envio em andamento por alguns minutos e depois pedir conferência no tribunal. Nesta tentativa, nada foi enviado.',
        open: 'Abrir o pacote',
    },
    acceptedLabel: 'Protocolo informado pelo tribunal',
    numberLabel: 'Número citado pelo tribunal em uma resposta inconclusiva',
    courtTimeLabel: 'Data e hora informadas pelo tribunal (horário de Brasília)',
    secondLabel: 'Outro número citado na mesma resposta',
    courtMessage: (message: string) => `Mensagem do tribunal: “${message}”`,
} as const;
