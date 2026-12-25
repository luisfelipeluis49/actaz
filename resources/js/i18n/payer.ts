/** Who pays the fee. Federal bodies, companies of the Union, states and cities withhold by rates of their own (#479). */
export const payerText = {
    title: 'Quem paga',
    label: 'Quem paga',
    hint: 'A retenção de IRRF e CSLL depende de quem paga (IN RFB 2.356/2026). Estatal federal é a empresa pública ou de economia mista da União; outra empresa que ela controla, só se usar recursos do Tesouro e o Siafi. Conselho profissional é autarquia da União: marque “União”. A OAB não é órgão público: marque “Empresa privada” (STF, Tema 1.054). Na dúvida, pergunte a quem paga.',
    unset: 'Não informado',
    choices: [
        { value: '0', label: 'Empresa privada, ou estatal de estado ou município' },
        { value: '1', label: 'União: órgão, autarquia ou fundação' },
        { value: 'estatal_federal', label: 'Empresa estatal federal' },
        { value: '2', label: 'Estado: órgão, autarquia ou fundação' },
        { value: '3', label: 'Distrito Federal: órgão, autarquia ou fundação' },
        { value: '4', label: 'Município: órgão, autarquia ou fundação' },
    ],
    agreement: 'Tem convênio com a União para reter a CSLL?',
    agreementHint: 'Com convênio, o estado ou município retém também 1% de CSLL. Quem paga sabe responder.',
    yes: 'Sim',
    no: 'Não',
    document: 'CNPJ do cliente',
    documentHint: 'A resposta fica guardada para este CNPJ.',
    change: (payer: string) => `Quem paga: ${payer}. Alterar`,
    save: 'Salvar quem paga',
};
