// pt-BR strings for electronic signatures ("Assinaturas", #67, ADR 0068).

export const signaturesPtBR = {
    pageTitle: 'Assinaturas',
    intro: 'Envie para assinatura eletrônica documentos aprovados do Cofre. Apenas o PDF aprovado segue para o provedor de assinatura, e somente quando você confirma o SHA-256 exibido. Documentos sigilosos, confidenciais ou de processo sigiloso nunca são enviados.',
    notConfigured:
        'Assinatura não configurada. Peça à administração para configurar o provedor de assinatura antes de enviar documentos.',
    listTitle: 'Solicitações',
    empty: 'Nenhuma solicitação de assinatura ainda.',
    emptyHint: 'Aprove um PDF no Cofre de documentos e envie-o daqui para assinatura.',
    hidden: 'Solicitações de documentos que você não pode ver não aparecem nesta lista.',
    status: {
        pending: 'Não enviada',
        sending: 'Enviando',
        sent: 'Aguardando signatários',
        signed: 'Assinada',
        refused: 'Recusada',
        cancelled: 'Cancelada',
        failed: 'Falhou',
    } as Record<string, string>,
    create: {
        title: 'Nova solicitação',
        document: 'Documento aprovado (PDF)',
        chooseDocument: 'Escolha um documento',
        noDocuments: 'Não há documentos aprovados em PDF disponíveis para você.',
        signers: 'Signatários (um por linha)',
        signersHint: 'Formato: Nome | email@dominio.com.br. Até 10 signatários.',
        submit: 'Criar solicitação',
    },
    detail: {
        document: 'Documento',
        digest: 'SHA-256 do documento (conferência)',
        version: 'Versão no Cofre',
        signers: 'Signatários',
        events: 'Histórico',
        noEvents: 'Sem eventos.',
        signedHash: 'SHA-256 da versão assinada',
        sentVia: 'Provedor',
        close: 'Fechar',
    },
    send: {
        title: 'Enviar para assinatura',
        explain:
            'Ao enviar, o PDF exato acima é transmitido ao provedor e os signatários recebem o convite por e-mail. Digite o SHA-256 para confirmar que é o documento que você revisou.',
        confirm: 'Digite o SHA-256 exibido acima',
        ack: 'Revisei o documento e confirmo o envio ao provedor.',
        submit: 'Enviar para assinatura',
    },
    consult: 'Consultar status no provedor',
    cancel: {
        submit: 'Cancelar solicitação',
        explain: 'Uma solicitação enviada é cancelada aqui. O cancelamento no provedor deve ser feito por lá.',
    },
    flash: {
        created: 'Solicitação de assinatura criada.',
    },
};

export function signatureStatusLabel(status: string): string {
    return signaturesPtBR.status[status] ?? status;
}

/** `2026-12-06T19:16:18Z`-style text from the server is already formatted in America/Sao_Paulo. */
export function shortDigest(hash: string): string {
    return hash.length > 16 ? `${hash.slice(0, 8)}…${hash.slice(-8)}` : hash;
}
