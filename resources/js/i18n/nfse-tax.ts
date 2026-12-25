/** Tax questions of the NFS-e settings and preview (#459). Each choice has one short explanation. */
export const nfseTaxText = {
    ibscbs: {
        label: 'IBS e CBS dos honorários',
        hint: 'Define o CST e o cClassTrib da nota, e com eles a alíquota de IBS e CBS. Confirme com seu contador.',
        unset: 'Selecione',
        reduced: 'Redução de 30% (CST 200 / 200052)',
        full: 'Alíquota cheia (CST 000 / 000001)',
        kept: (cst: string, classification: string) => `Códigos atuais (CST ${cst} / ${classification})`,
        operation: 'Código da operação (cIndOp)',
        operationHint: 'Para honorários, o ActaZ propõe 100301. Confirme com seu contador.',
        requirementsTitle:
            'A redução de 30% vale só se o escritório cumpre os cinco requisitos (LC 214/2025, art. 127):',
        requirements: [
            'os sócios têm habilitação profissional ligada às atividades do escritório e são fiscalizados pelo conselho profissional (OAB);',
            'nenhuma empresa é sócia do escritório;',
            'o escritório não é sócio de outra empresa;',
            'o escritório só exerce as atividades para as quais os sócios são habilitados;',
            'os próprios sócios prestam os serviços principais, com ajuda de auxiliares e colaboradores.',
        ],
        confirm: 'Confirmo, como administrador, que o escritório cumpre os cinco requisitos.',
        confirmed: (date: string) => `Requisitos confirmados em ${date}.`,
    },
    simples: {
        title: 'Simples Nacional a partir de 2027',
        note: 'O ActaZ ainda não emite notas de escritórios do Simples: falta o governo publicar o layout com os campos de IBS e CBS.',
        ibscbs: 'IBS e CBS a partir de 2027',
        ibscbsHint: 'Define onde o escritório paga IBS e CBS. A resposta fica guardada. Confirme com seu contador.',
        ibscbsUnset: 'Ainda não informado',
        inDas: 'Tudo dentro do DAS',
        ibsOutside: 'CBS no DAS, IBS fora (sublimite)',
        bothOutside: 'Tudo fora do DAS (regime regular)',
    },
    saoPaulo: {
        title: 'Prefeitura de São Paulo',
        note: (start: string) =>
            `O ActaZ emite notas de serviços a partir de ${start}. Para uma fatura de mês anterior, a prévia pede o dia do serviço. O escritório com ISS fixo precisa de um teste aceito antes da primeira nota real. Em Homologação, a prefeitura só confere os dados e nenhuma nota é criada.`,
        fixedIss: {
            untested: 'ISS fixo: nenhum teste foi aceito ainda. O primeiro teste envia a alíquota 0,00.',
            zeroRefused: (date: string) =>
                `ISS fixo: a prefeitura recusou a alíquota 0,00 em ${date}. Escolha na prévia a forma do próximo teste.`,
            accepted: (rate: string, date: string) =>
                `ISS fixo: a prefeitura aceitou a alíquota ${rate} em um teste em ${date}. As notas usam essa forma. Se mudar o CNPJ, a Inscrição Municipal ou o código de serviço, faça outro teste.`,
        },
    },
    split: {
        title: 'Como a nota divide o valor combinado',
        service: 'Valor dos serviços',
        cbs: 'CBS',
        ibs: 'IBS',
        total: 'Total da nota',
        included: 'CBS e IBS já estão dentro do valor combinado: o cliente não paga nada a mais.',
        estimateTitle: 'Conta do ActaZ para o valor combinado',
        estimate: 'A prefeitura calcula os impostos da nota, e os valores dela podem ser diferentes.',
        estimateShortfall: (amount: string) =>
            `As parcelas somam ${amount} a menos por arredondamento. A nota sai com o valor combinado.`,
        shortfall: (amount: string, invoiceNet: string) =>
            `Faltam ${amount} para o valor combinado (diferença de arredondamento): nenhum valor de serviço chega ao total exato, e a nota nunca passa dele. O valor líquido a pagar na fatura permanece ${invoiceNet}.`,
    },
    differingTotal: (amount: string) =>
        `O total desta nota é ${amount}, diferente do que a prévia mostrou. A prefeitura pode ter outra alíquota de ISS. A nota vale e a fatura não muda; confira com seu contador.`,
    differingIss: (note: string, announced: string) =>
        `A prefeitura calculou ${note} de ISS nesta nota, e a conta do ActaZ é ${announced}. A nota vale e a fatura não muda. Seu contador decide quanto pagar e se é o caso de contestar.`,
    /** Answers for one note, in the preview. */
    noteQuestions: {
        title: 'Sobre esta nota',
        day: 'Dia do serviço',
        dayRequired:
            'O mês da fatura já terminou. A prefeitura usa este dia como data do serviço: informe o dia real, que o ActaZ não sugere.',
        dayOptional: 'Preencha só se o serviço foi prestado antes de hoje. Em branco, a nota leva a data de hoje.',
        dayOutside: (first: string, last: string) => `Informe um dia entre ${first} e ${last}.`,
        rate: 'Alíquota do ISS fixo neste teste',
        rateHint: (date: string) =>
            `A prefeitura recusou a alíquota 0,00 em ${date}. Se aceitar outra forma, o ActaZ a guarda para as notas reais.`,
        rateUnset: 'Selecione',
        rateFive: '0,05 (falta confirmar se a prefeitura zera o ISS)',
        rateZero: '0,00 (tentar de novo)',
    },
    /** Beside every field where a person types an agreed fee. */
    agreedFee: {
        label: 'CBS e IBS no valor combinado',
        included: 'O valor combinado já inclui CBS e IBS. Leve isso em conta ao definir o preço.',
        example: (fee: string, tax: string) => `Em ${fee}, cerca de ${tax} são desses impostos.`,
    },
    approximate: {
        title: 'Total aproximado de tributos (Lei 12.741/2012)',
        note: 'Percentuais que a nota mostra ao cliente. Peça os valores ao seu contador; se não houver tributo, escreva 0.',
        federal: 'Tributos federais (%)',
        state: 'Tributos estaduais (%)',
        city: 'Tributos municipais (%)',
        source: 'Fonte dos percentuais',
        sourceHint: 'De onde vieram os valores (ex.: tabela usada pelo contador).',
        sourceDate: 'Data da fonte',
    },
    purchase: {
        title: 'Venda para órgão público',
        kind: 'Como o pagamento e o serviço se relacionam?',
        kindHint: 'A nota para órgão público precisa desta informação. Confirme com seu contador.',
        kinds: [
            { value: '1', label: 'Serviço agora, pagamento depois' },
            { value: '2', label: 'Pagamento de uma nota anterior' },
            { value: '3', label: 'Serviço já pago em nota anterior' },
            { value: '4', label: 'Pagamento agora, serviço depois' },
            { value: '5', label: 'Serviço e pagamento juntos' },
        ],
        reference: 'Chave de acesso da nota anterior (50 caracteres)',
        referenceHint: 'Está na nota emitida antes para este mesmo serviço.',
    },
};
