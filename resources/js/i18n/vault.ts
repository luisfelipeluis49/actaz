export const vaultPtBR = {
    pageTitle: 'Cofre de documentos',
    pageDescription:
        'Documentos criptografados e armazenados em espaço privado. Os acessos são registrados para auditoria.',
    addDocument: 'Adicionar documento',
    title: 'Título',
    kind: 'Tipo de documento',
    linkedCase: 'Processo vinculado',
    linkedContact: 'Cliente ou contato vinculado',
    noLink: 'Nenhum',
    file: 'Arquivo',
    acceptedFiles: 'PDF, JPEG ou PNG, até 10 MB.',
    upload: 'Salvar documento',
    uploading: 'Enviando…',
    storedDocuments: 'Documentos armazenados',
    empty: 'Nenhum documento armazenado.',
    download: 'Baixar',
    remove: 'Remover',
    removeConfirmation: (title: string) =>
        `Remover “${title}” do Cofre? O registro ficará retido conforme as regras de conservação.`,
    noLinkedRecord: 'Sem vínculo',
    sentBy: (name: string) => `Enviado por ${name}`,
    sha256: (hash: string) => `SHA-256: ${hash}`,
    kindLabels: {
        contract: 'Contrato',
        petition: 'Petição',
        power_of_attorney: 'Procuração',
        evidence: 'Prova ou documento',
        receipt: 'Comprovante',
        other: 'Outro',
    } as Record<string, string>,
    genericDocument: 'Documento',
};

export function formatVaultSizeBR(size: number): string {
    return size < 1024 * 1024
        ? `${new Intl.NumberFormat('pt-BR', { maximumFractionDigits: 0 }).format(Math.max(1, Math.round(size / 1024)))} KB`
        : `${new Intl.NumberFormat('pt-BR', { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(size / (1024 * 1024))} MB`;
}
