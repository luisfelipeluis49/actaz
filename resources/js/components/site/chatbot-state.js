export const initialChatState = {
    phase: 'faq',
    step: 0,
    values: { name: '', email: '', subject: '', description: '' },
};

const fields = ['name', 'email', 'subject', 'description'];

export function transitionChat(state, event) {
    if (event.type === 'start-triage') return { ...state, phase: 'triage' };
    if (event.type === 'edit' && state.phase === 'ready') return { ...state, phase: 'triage', step: 0 };
    if (event.type === 'answer' && state.phase === 'triage') {
        const values = { ...state.values, [fields[state.step]]: event.value };
        return state.step === fields.length - 1
            ? { ...state, values, phase: 'ready' }
            : { ...state, values, step: state.step + 1 };
    }
    if (event.type === 'submitted' && state.phase === 'ready') return { ...state, phase: 'complete' };
    return state;
}
