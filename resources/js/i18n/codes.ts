/** Words for codes the database keeps. A code without words is named as unknown, never shown as it is (#519). */
export function codeWords(words: Record<string, string>, code: string, unknown = 'Outro'): string {
    return words[code] ?? unknown;
}

export const accessResourceWords: Record<string, string> = {
    legal_case: 'Processo',
    vault_document: 'Documento do Cofre',
};

export const accessActionWords: Record<string, string> = {
    open: 'Abertura',
    download: 'Download',
};

export const signatureEventWords: Record<string, string> = {
    criada: 'Solicitação criada',
    envio_iniciado: 'Envio iniciado',
    enviada: 'Enviada ao provedor',
    assinada: 'Assinada',
    recusada: 'Recusada por signatário',
    cancelada: 'Cancelada',
    falha_leitura: 'Falha ao ler o documento',
    falha_envio: 'Falha no envio',
    envio_expirado: 'Envio sem resposta do provedor',
    documento_removido: 'Documento removido do Cofre',
    documento_alterado: 'Documento alterado depois da solicitação',
    arquivo_invalido: 'Arquivo que não pode ser enviado para assinatura',
};
