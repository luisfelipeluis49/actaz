/** The assistant of the shell (#394). Pages use `AskAssistant`, `useAssistant` and `useAssistantScreen`. */
export { AskAssistant } from './AskAssistant';
export { AssistantDock } from './AssistantDock';
export { AssistantPill } from './AssistantPill';
export { AssistantProvider, hasAssistant } from './AssistantProvider';
export { useAssistant, useAssistantScreen } from './context';
export type { AgentRun, AskContext } from './types';
export { useAssistantCommand } from './useAssistantCommand';
export { useOpenAssistant } from './useToggle';

/* The parts of the Assistente pages. */
export { FollowUp } from './FollowUp';
export { PageComposer } from './PageComposer';
export { PageTasks, useOlder } from './PageTasks';
export { NotConfigured } from './AiOffNotice';
export { SessionRuns } from './RunList';
export { useSessionRuns } from './useSessionRuns';
export { conversationName } from './wording';
