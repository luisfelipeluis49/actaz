export type ChatField = 'name' | 'email' | 'subject' | 'description';
export type ChatState = {
    phase: 'faq' | 'triage' | 'ready' | 'complete';
    step: number;
    values: Record<ChatField, string>;
};
export const initialChatState: ChatState;
export function transitionChat(
    state: ChatState,
    event: { type: 'start-triage' | 'edit' } | { type: 'answer'; value: string } | { type: 'submitted' },
): ChatState;
