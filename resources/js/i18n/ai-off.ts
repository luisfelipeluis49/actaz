/** What is missing when the AI is off, and to whom to go (#519). */
export type AiOff = {
    reason: 'server_key' | 'server_terms' | 'switched_off' | 'not_accepted';
    /** The page to fix it, only when this person may open it. */
    href: string | null;
};

const ON_THE_SERVER = 'Só quem cuida da instalação do ActaZ pode fazer isso: fale com essa pessoa.';

const ASK_ADMINISTRATOR = 'Peça a um administrador do escritório';

export const aiOffText = {
    title: 'IA indisponível',
    /* Before the server has said why: nothing is guessed. */
    unknown: 'A IA no ERP não está disponível agora.',
    link: 'Abrir Identidade do site',
    reasons: {
        server_key: () => `Falta no servidor a chave da API do Google Gemini. ${ON_THE_SERVER}`,
        server_terms: () =>
            `Falta no servidor a confirmação de que a conta da API do Google Gemini é paga. ${ON_THE_SERVER}`,
        switched_off: (canOpen: boolean) =>
            `A IA no ERP está desativada neste escritório. ${
                canOpen ? 'Você pode ativá-la' : `${ASK_ADMINISTRATOR} para ativá-la`
            } em Identidade do site, depois de salvar lá os dados da transferência internacional.`,
        not_accepted: (canOpen: boolean) =>
            `A IA no ERP está ativada, mas falta o aceite do escritório sobre a transferência internacional de dados. ${
                canOpen ? 'Desative e ative de novo' : `${ASK_ADMINISTRATOR} para desativar e ativar de novo`
            } em Identidade do site.`,
    },
};

export function aiOffSentence(off: AiOff | null | undefined): string {
    return off ? aiOffText.reasons[off.reason](off.href !== null) : aiOffText.unknown;
}
