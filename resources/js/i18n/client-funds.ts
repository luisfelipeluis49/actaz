export const clientFundsText = {
    title: 'Valores de terceiros',
    statement: 'Prestação de contas',
    receipt: 'Registrar recebimento',
    balances: 'Saldo por cliente',
    receiptList: 'Recebimentos e prazos',
    authorizations: 'Autorizações para retenção de honorários',
    statementBuilder: 'Montar prestação de contas e repasse',
    issuedStatements: 'Prestações emitidas',
    bankDetails: 'Dados para transferência',
    liabilityHint:
        'Recebimentos destinados aos clientes ficam registrados como passivo e só são repassados com prestação de contas. Cadastre uma conta transitória de terceiros para separar esses valores.',
    noBalance: 'Não há saldo de clientes pendente.',
    transitAccountWarning:
        'A conta transitória de terceiros é recomendada; será solicitada confirmação antes do registro.',
    statementExplanation:
        'Selecione recibos de um único cliente. As despesas precisam estar pendentes de reembolso e ter comprovante. A confirmação cria o snapshot imutável e seus lançamentos em uma transação.',
    bankDetailsExplanation:
        'Os dados bancários e chaves PIX ficam criptografados e são apagados quando o saldo do cliente chega a zero. Também podem ser removidos manualmente.',
    noMembers: 'Documento destinado ao cliente.',
} as const;
