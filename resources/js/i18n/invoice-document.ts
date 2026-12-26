/** What the client reads on an invoice besides its amounts, and where the firm sets it (#519, ADR 0099). */
export const invoiceDocumentText = {
    client: 'Cliente',
    howToPay: 'Como pagar',
    pix: (kind: string) => `PIX (${kind})`,
    bank: (bank: string, branch: string, account: string) => `Banco ${bank}, agência ${branch}, conta ${account}`,
    holder: 'Titular',
    receipt: 'As retenções de IRPF e INSS, quando houver, são calculadas por quem paga.',
    contributionsNotDeducted:
        'PIS, COFINS e CSLL não foram descontados nesta fatura. Se o pagamento estiver sujeito a essa retenção, o valor a pagar será menor.',
    typed: {
        contribuicoes: 'PIS, COFINS e CSLL retidos (valor informado)',
        orgao_publico: 'Retido pelo órgão público (valor informado)',
        recibo: 'IRPF e INSS retidos (valor informado)',
        unknown: 'Tributos federais retidos (valor informado)',
    },

    itemText: 'O que o cliente lê nesta linha',
    itemTextHint:
        'Diga o que foi feito, sem estratégia nem comentários internos. Vazio, aparece “Serviços advocatícios”.',
    itemTextOf: (done: string) => `Alterar texto para o cliente da atividade de ${done}`,
    changeText: 'Alterar texto',
    saveText: 'Salvar texto',
    cancel: 'Cancelar',
    workNote: 'Anotação da equipe (o cliente não vê)',
    useNote: 'Copiar para o texto do cliente',

    noAccount: 'As faturas ainda não dizem ao cliente onde pagar.',
    clientMoney:
        'As faturas não mostram onde pagar: a conta escolhida guarda dinheiro de clientes que ainda não foi repassado. Repasse esse dinheiro ou escolha outra conta.',
    lostAccount:
        'As faturas não mostram todos os dados de pagamento: o número da conta ou a chave PIX está guardado, mas não pôde ser lido.',
    lostAccountAdmin: 'Digite esses dados de novo em Financeiro, na aba Contas, ou fale com o suporte.',
    noAccountAdmin: 'Escolha a conta e a chave PIX em Financeiro, na aba Contas.',
    noAccountOther: 'Peça a um administrador para escolher a conta e a chave PIX em Financeiro, na aba Contas.',
    openAccounts: 'Abrir Financeiro',

    onInvoices: 'Aparece nas faturas',
    receivingAction: 'Dados para receber',
    receivingTitle: (name: string) => `Dados para receber em ${name}`,
    receivingIntro:
        'O cliente vê estes dados na fatura e no PDF, com o nome do escritório como titular. Confira com cuidado: é para cá que ele vai pagar.',
    pixKey: 'Chave PIX',
    pixKeyHint: 'CPF, CNPJ, e-mail, telefone com +55 ou chave aleatória.',
    bankCode: 'Código do banco',
    branch: 'Agência',
    accountNumber: 'Número da conta',
    accountNumberHint: 'Com o dígito, como no extrato. Exemplo: 12345-X.',
    lostPixKey: 'A chave guardada está ilegível. Digite a chave de novo. Em branco, ela fica como está.',
    keepNumber: (last: string | null) => `Deixe em branco para manter o número atual${last ? ` (final ${last})` : ''}.`,
    show: 'Mostrar esta conta nas faturas',
    showHint: 'Só uma conta aparece. Escolher esta tira a outra das faturas, inclusive das já emitidas.',
    saveReceiving: 'Salvar dados',
};
