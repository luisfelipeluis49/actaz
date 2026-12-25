/** pt-BR strings of the Certificate Custody Vault and the automated PJe filing panel (#359, ADR 0079). */
import type { BadgeTone } from '../components/ui';
import { formatDateTime } from './filingPackages';

export const CREDENTIALS_BASE = '/erp/juridico/certificados';

/** Version of the consent term the lawyer accepts on enrollment (sent as `consent_version`). */
export const CONSENT_VERSION = '2026-12-19.v1';

/** Largest `.pfx`/`.p12` the server accepts (`services::certificates::MAX_PFX_BYTES`, 64 KB). */
export const MAX_PFX_BYTES = 64 * 1024;

export const CLOUD_A3_PROVIDERS = [
    { value: 'birdid', label: 'BirdID' },
    { value: 'vidaas', label: 'VIDaaS' },
    { value: 'safeid', label: 'SafeID' },
];

export const credentialStatusTones: Record<string, BadgeTone> = {
    active: 'success',
    revoked: 'danger',
    expired: 'warning',
};

export const usageOutcomeTones: Record<string, BadgeTone> = {
    ok: 'success',
    denied: 'warning',
    error: 'danger',
};

export const usageOutcomeLabels: Record<string, string> = {
    ok: 'Sucesso',
    denied: 'Negado',
    error: 'Erro',
};

const security = {
    title: 'Como protegemos seus certificados',
    items: [
        'Certificado A3 em nuvem (BirdID, VIDaaS, SafeID) ainda não está disponível porque exige conta de integrador em um provedor credenciado; quando habilitado, apenas o hash (signHash) sairá do ActaZ.',
        'A custódia de certificado A1 é opcional: exige habilitação pelo administrador do escritório e consentimento expresso do próprio advogado titular.',
        'Cada escritório tem sua própria chave de criptografia (envelope encryption); arquivo e senha nunca são exibidos nem registrados em log.',
        'Ao revogar, o material criptográfico é eliminado imediatamente e de forma definitiva.',
        'Nenhum CAPTCHA é resolvido ou contornado. Em caso de bloqueio ou dúvida após o envio, o pacote segue para conferência manual no tribunal.',
    ],
};

const optIn = {
    title: 'Custódia opt-in de certificado A1',
    enabled: 'Habilitada para o escritório',
    disabled: 'Desabilitada para o escritório',
    since: 'Habilitada em',
    adminDescription:
        'Ao habilitar, advogados do escritório poderão guardar o próprio certificado A1 (e-CPF) em custódia criptografada. O protocolo automatizado no PJe ainda não está disponível; um certificado guardado agora não será usado até que o canal seja habilitado.',
    readOnly: 'Somente o administrador do escritório pode habilitar ou desabilitar a custódia de certificado A1.',
    enable: 'Habilitar custódia A1',
    disable: 'Desabilitar custódia A1',
    enableTitle: 'Habilitar custódia de certificado A1',
    disableTitle: 'Desabilitar custódia de certificado A1',
    disableDescription:
        'Novos certificados A1 deixarão de ser aceitos. Os certificados já cadastrados continuam ativos até serem revogados pelo titular ou por um administrador.',
    acknowledge:
        'Declaro, em nome do escritório, ciência de que a custódia de certificado A1 é opcional, que cada advogado deve consentir expressamente com a guarda do próprio certificado e que o escritório responde pelo uso dessas credenciais.',
    acknowledgeRequired: 'Confirme a ciência dos termos de custódia de certificado A1 antes de habilitar.',
    cancel: 'Voltar',
    confirmEnable: 'Habilitar',
    confirmDisable: 'Desabilitar',
};

const fields = {
    provider: 'Provedor',
    providerPlaceholder: 'Selecione o provedor',
    label: 'Rótulo',
    labelHint: 'Ex.: e-CPF Dra. Ana — BirdID',
    subjectCn: 'Titular (CN do certificado)',
    oabMasked: 'OAB (mascarada)',
    oabHint: 'Ex.: SP ***456',
    issuerCn: 'Autoridade certificadora (opcional)',
    serialNumber: 'Número de série (opcional)',
    expiresAt: 'Validade (opcional)',
    credentialRef: 'Identificador da credencial no provedor',
    credentialRefHint: 'Referência fornecida pelo provedor. É gravada criptografada e nunca é exibida novamente.',
    pin: 'Senha/PIN do certificado',
    pinHint: 'Gravada criptografada; nunca é exibida nem registrada.',
    pfx: 'Arquivo do certificado (.pfx ou .p12)',
    pfxHint: 'Até 64 KB. Titular, CPF e validade são lidos diretamente do arquivo.',
};

const enroll = {
    title: 'Cadastrar certificado',
    description: 'Cadastre o seu próprio certificado digital para uso nos canais de protocolo habilitados.',
    recommended: 'Recomendado',
    unavailable: 'Indisponível no momento',
    optional: 'Opcional',
    cloudTitle: 'Certificado A3 em nuvem (signHash)',
    cloudDescription:
        'A chave privada permanece no provedor (BirdID, VIDaaS ou SafeID) e o ActaZ solicita apenas a assinatura do hash de cada petição.',
    cloudUnavailable:
        'Ainda não está disponível porque exige conta de integrador em um provedor de certificado A3 em nuvem.',
    cloudOpen: 'Cadastrar A3 em nuvem',
    cloudConsent:
        'Autorizo o ActaZ a solicitar ao meu provedor de certificado em nuvem a assinatura (signHash) dos documentos que eu confirmar para protocolo, e declaro que este certificado é meu (e-CPF pessoal).',
    a1Title: 'Certificado A1 (.pfx / .p12)',
    a1Description:
        'Somente o próprio advogado pode cadastrar o seu e-CPF. Arquivo e senha são gravados criptografados, nunca são exibidos e são eliminados na revogação.',
    a1Open: 'Cadastrar certificado A1',
    a1Disabled:
        'A custódia de certificado A1 está desabilitada. O administrador do escritório precisa habilitá-la antes do cadastro.',
    a1CpfMissing:
        'O seu CPF ainda não está registrado neste escritório. Peça a um administrador que o registre em “CPF dos titulares”, nesta página, antes de cadastrar o certificado.',
    a1Consent:
        'Declaro que sou o titular deste certificado A1 (e-CPF pessoal) e consinto com a sua guarda criptografada pelo ActaZ, exclusivamente para protocolos que eu mesmo confirmar. Sei que posso revogar a qualquer momento, com eliminação imediata do arquivo e da senha.',
    consentRequired: 'É obrigatório aceitar o termo de consentimento para cadastrar a credencial.',
    labelRequired: 'Informe um rótulo.',
    subjectRequired: 'Informe o titular (CN) do certificado.',
    providerRequired: 'Selecione o provedor Cloud A3.',
    refRequired: 'Informe a referência da credencial Cloud A3.',
    pinRequired: 'Informe a senha/PIN do certificado.',
    pfxRequired: 'Selecione o arquivo .pfx ou .p12.',
    pfxTooLarge: 'O arquivo excede 64 KB.',
    inspectAction: 'Ler dados do certificado',
    inspectLoading: 'Lendo certificado…',
    inspectRequired: 'Leia e confira os dados do certificado antes de confirmar o cadastro.',
    inspectError: 'Não foi possível ler o arquivo .pfx/.p12. Verifique o arquivo e a senha.',
    inspectTooMany: 'Muitas leituras em pouco tempo. Aguarde um minuto e tente novamente.',
    inspectedTitle: 'Dados lidos do certificado (confira antes de salvar)',
    inspectedHolder: 'Titular',
    inspectedCpf: 'CPF',
    inspectedIssuer: 'Autoridade certificadora',
    inspectedSerial: 'Número de série',
    inspectedValidity: 'Vigência',
    inspectedOwnership:
        'O CPF do certificado é o mesmo que o administrador registrou para você neste escritório. Confira o titular e a vigência antes de cadastrar.',
    noPermission: 'Seu perfil não permite cadastrar certificados.',
    cancel: 'Cancelar',
    submit: 'Cadastrar',
};

const table = {
    title: 'Certificados cadastrados',
    caption: 'Certificados digitais cadastrados (somente metadados)',
    label: 'Rótulo',
    kind: 'Tipo',
    owner: 'Titular',
    subject: 'Certificado',
    expires: 'Validade',
    status: 'Situação',
    consented: 'Consentimento',
    actions: 'Ações',
    empty: 'Nenhum certificado cadastrado.',
    revoke: 'Revogar e expurgar',
    revokeTitle: 'Revogar e expurgar certificado',
    revokeWarning:
        'A revogação é imediata e definitiva: o material criptográfico (chave, arquivo e senha) é eliminado do cofre e não pode ser recuperado. Protocolos automatizados com este certificado deixam de ser possíveis.',
    keep: 'Manter certificado',
    confirmRevoke: 'Revogar e expurgar',
};

const usage = {
    title: 'Trilha de uso dos certificados',
    description: 'Registro somente de inclusão: cada cadastro, assinatura, autenticação e revogação.',
    caption: 'Trilha de auditoria de uso dos certificados',
    when: 'Data',
    action: 'Ação',
    outcome: 'Resultado',
    actor: 'Responsável',
    court: 'Tribunal',
    package: 'Pacote',
    openPackage: 'Abrir pacote',
    empty: 'Nenhum uso registrado.',
};

const bot = {
    title: 'Protocolo automatizado (PJe MNI)',
    description: 'Envie o pacote confirmado diretamente ao PJe via MNI 2.2.2 com o seu próprio certificado.',
    assistedTitle: 'Protocolo assistido',
    assistedDescription:
        'O protocolo automatizado não está disponível para este pacote no momento. Protocole a petição diretamente no portal do tribunal e registre o número do protocolo e o comprovante abaixo para arquivá-los no Cofre.',
    assistedDescriptionNoForm:
        'O protocolo automatizado não está disponível para este pacote no momento. Após confirmar o pacote, protocole a petição no portal do tribunal e registre o comprovante para arquivá-lo no Cofre.',
    assistedInitialPetition:
        'Petição inicial exige distribuição com dados básicos e ainda não é suportada no protocolo automatizado. Protocole diretamente no portal do tribunal e registre o número do protocolo e o comprovante abaixo para arquivá-los no Cofre.',
    assistedInitialPetitionNoForm:
        'Petição inicial exige distribuição com dados básicos e ainda não é suportada no protocolo automatizado. Após confirmar o pacote, protocole no portal do tribunal e registre o comprovante para arquivá-lo no Cofre.',
    assistedInstanceUnknown:
        'A instância do processo (1º grau, 2º grau ou tribunal superior) ainda não está informada no cadastro. Defina a instância do processo ou protocole no portal do tribunal e registre o comprovante abaixo para arquivá-lo no Cofre.',
    assistedInstanceUnknownNoForm:
        'A instância do processo (1º grau, 2º grau ou tribunal superior) ainda não está informada no cadastro. Defina a instância do processo ou, após confirmar o pacote, protocole no portal do tribunal e registre o comprovante no Cofre.',
    assistedAppealOrInstance:
        'Este tribunal não possui endpoint MNI homologado para a instância ou fase recursal deste processo. Protocole a petição diretamente no portal do tribunal e registre o número do protocolo e o comprovante abaixo para arquivá-los no Cofre.',
    assistedAppealOrInstanceNoForm:
        'Este tribunal não possui endpoint MNI homologado para a instância ou fase recursal deste processo. Após confirmar o pacote, protocole a petição no portal do tribunal e registre o comprovante para arquivá-lo no Cofre.',
    handoffTitle: 'Conferência no tribunal necessária',
    handoffDescription:
        'O envio anterior não teve confirmação conclusiva: confira no tribunal antes de protocolar de novo. Se o protocolo já constar nos autos, registre o número e o comprovante abaixo.',
    handoffDescriptionNoForm:
        'O envio anterior não teve confirmação conclusiva: confira no tribunal antes de protocolar de novo.',
    submittingTitle: 'Protocolo em andamento',
    submittingDescription:
        'O envio está em andamento. Esta página atualiza automaticamente; se o envio travar, o status será atualizado em até cerca de 5 minutos. Confira no tribunal antes de protocolar de novo.',
    courtCheckBlocked:
        'Houve tentativa anterior sem confirmação conclusiva. Confira no tribunal antes de protocolar de novo e registre que o protocolo não consta nos autos para liberar novo envio automático.',
    protocolAlreadyReturned: (protocol: string, hasReceiptForm: boolean, secondary?: string | null) => {
        const nums = secondary ? `${protocol} e ${secondary}` : protocol;
        return hasReceiptForm
            ? `O tribunal retornou o protocolo ${nums}. Confira no tribunal antes de protocolar de novo e registre o comprovante abaixo; não é possível declarar ausência de protocolo.`
            : `O tribunal retornou o protocolo ${nums}. Confira no tribunal antes de protocolar de novo; não é possível declarar ausência de protocolo.`;
    },
    protocolUnconfirmedNotice: (protocol: string, hasReceiptForm: boolean, secondary?: string | null) => {
        const label = secondary ? `os números ${protocol} e ${secondary}` : `o número ${protocol}`;
        return hasReceiptForm
            ? `A resposta do tribunal foi inconclusiva e citou ${label} (não confirmado). Confira nos autos: registre o comprovante abaixo com o número efetivo encontrado no tribunal ou informe uma justificativa por escrito para descartar este número e declarar que o protocolo não consta.`
            : `A resposta do tribunal foi inconclusiva e citou ${label} (não confirmado). Confira nos autos antes de protocolar de novo ou informe uma justificativa por escrito para descartar este número e declarar que o protocolo não consta.`;
    },
    caseUnresolvedHandoff:
        'Este processo possui outro pacote com envio inconclusivo ainda sem conferência no tribunal: confira no tribunal antes de protocolar de novo.',
    courtCheckLabel: 'Confirmo que conferi os autos no portal do tribunal e o protocolo não consta',
    courtCheckRequired: 'Marque a confirmação de que conferiu no tribunal antes de registrar.',
    courtCheckReasonLabel: 'Justificativa para descartar o número não confirmado',
    courtCheckReasonHint:
        'Obrigatório quando o tribunal citou um número em resposta inconclusiva (5 a 500 caracteres). Fica visível no pacote e, em processo sem sigilo, entra na cópia de dados que o cliente pode pedir (LGPD).',
    courtCheckReasonRequired:
        'Informe a justificativa por escrito (entre 5 e 500 caracteres) para descartar o número não confirmado.',
    courtCheckSubmit: 'Registrar conferência no tribunal',
    channels: 'Canais disponíveis',
    channel: 'Canal',
    mni: 'PJe MNI 2.2.2',
    credential: 'Certificado',
    credentials: 'Seus certificados ativos',
    recommended: 'Recomendado',
    optIn: 'Opt-in',
    noCredentials: 'Você não tem certificado válido para protocolo automatizado. Gerencie seus certificados em',
    noCredentialsLink: 'Certificados (Peticionamento)',
    guardrail:
        'Nenhum CAPTCHA é resolvido automaticamente; em caso de bloqueio ou resposta inconclusiva, confira no tribunal antes de tentar de novo.',
    notReady: 'Disponível depois da confirmação do pacote (e da dupla checagem, quando exigida).',
    notConfirmer: 'Somente o advogado que confirmou o pacote pode executar o protocolo automatizado (Súmula 115 STJ).',
    expires: 'validade',
    submit: 'Protocolar automaticamente',
};

const memberCpf = {
    title: 'CPF dos titulares',
    description:
        'Cada pessoa só pode guardar o próprio certificado. O ActaZ compara o CPF do arquivo com o CPF que um administrador registrou aqui.',
    caption: 'CPF registrado de cada membro do escritório',
    member: 'Membro',
    memberPlaceholder: 'Selecione o membro',
    cpf: 'CPF',
    cpfHint: 'Confira em um documento oficial. É gravado criptografado e depois mostra só os dois últimos dígitos.',
    recorded: 'CPF registrado',
    missing: 'Não registrado',
    submit: 'Registrar CPF',
};

const homologation = {
    title: 'Ambiente de homologação (teste)',
    badge: 'Teste — sem efeito jurídico',
    description:
        'Ferramenta restrita a administradores para validar a conectividade MNI 2.2.2 com um tribunal em ambiente de homologação. O documento e o número do processo enviados são inventados.',
    warning:
        'Este é um ambiente de teste separado da produção: nenhum processo real, pacote de petição ou prazo é enviado nem marcado como protocolado. O certificado, porém, é o seu de verdade: o tribunal recebe o certificado, uma assinatura feita com ele e o seu CPF.',
    disabled:
        'O ambiente de homologação está desabilitado neste servidor ou nenhum tribunal possui endpoint de homologação verificado.',
    court: 'Tribunal (homologação)',
    credential: 'Seu certificado A1 (será apresentado ao tribunal)',
    submit: 'Enviar teste de homologação',
    noA1: 'Cadastre um certificado A1 pessoal ativo para executar testes de homologação.',
};

export const credentialsText = {
    navLabel: 'Certificados (Peticionamento)',
    pageTitle: 'Certificados para peticionamento',
    intro: 'Cofre de certificados digitais para peticionamento. O protocolo automatizado no PJe ainda não está disponível; certificados cadastrados agora ficam guardados criptografados e não serão usados até que o canal seja habilitado. Apenas metadados são exibidos; chaves, arquivos e senhas nunca saem do cofre.',
    unknown: '—',
    security,
    optIn,
    fields,
    enroll,
    table,
    usage,
    bot,
    homologation,
    memberCpf,
};

export function credentialStatusTone(status: string): BadgeTone {
    return credentialStatusTones[status] ?? 'neutral';
}

export function botChannelLabel(channel: string): string {
    if (channel === 'pje_mni') return bot.mni;
    return channel;
}

/** Badge of a credential kind on the bot panel: Cloud A3 is recommended, A1 is opt-in. */
export function kindBadge(kind: string): { label: string; tone: BadgeTone } {
    return kind === 'cloud_a3' ? { label: bot.recommended, tone: 'success' } : { label: bot.optIn, tone: 'gold' };
}

/** Timestamp as `dd/MM/yyyy` in America/Sao_Paulo (certificate validity). */
export function formatDay(value: string | null | undefined): string {
    return value ? formatDateTime(value).slice(0, 10) : credentialsText.unknown;
}

export function kindName(kind: string): string {
    return kind === 'cloud_a3' ? 'A3 em nuvem' : 'A1';
}

export function assistedReasonDescription(reason: string | null | undefined, hasReceiptForm: boolean): string {
    if (reason === 'initial_petition_unsupported') {
        return hasReceiptForm ? bot.assistedInitialPetition : bot.assistedInitialPetitionNoForm;
    }
    if (reason === 'instance_unknown') {
        return hasReceiptForm ? bot.assistedInstanceUnknown : bot.assistedInstanceUnknownNoForm;
    }
    if (reason === 'case_on_appeal' || reason === 'instance_unsupported') {
        return hasReceiptForm ? bot.assistedAppealOrInstance : bot.assistedAppealOrInstanceNoForm;
    }
    return hasReceiptForm ? bot.assistedDescription : bot.assistedDescriptionNoForm;
}
