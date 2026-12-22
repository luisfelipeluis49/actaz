import { useAssistantState, useLink, useOnOwnPage } from './context';

/** Whether the panel is on screen: open, and not on a page that shows the cards itself. */
export function usePanelOpen(): boolean {
    const { available } = useLink();
    const open = useAssistantState((state) => state.open);
    return !useOnOwnPage() && available && open;
}
