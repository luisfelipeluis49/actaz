import { assistantText as text } from '../../i18n/assistente';
import { Button } from '../ui';
import { cn } from '../ui/cn';
import { useActions, useAssistantState } from './context';
import { Room } from './rooms';

/** The tasks could not be read. What is already on screen stays. */
export function TroubleLine({ className }: { className?: string }) {
    const trouble = useAssistantState((state) => state.trouble);
    const { refresh } = useActions();
    if (trouble === null) return null;
    const again = trouble === 'expired' ? () => window.location.reload() : () => void refresh();
    return (
        <Room className={cn('shrink-0', className)}>
            <div
                role="status"
                className="mb-2.5 flex items-center justify-between gap-3 rounded-xl bg-warning-subtle py-1.5 pr-1.5 pl-3.5 text-[0.8125rem] text-warning-emphasis"
            >
                {text.panel.trouble[trouble]}
                {trouble !== 'denied' && (
                    <Button size="sm" variant="secondary" onClick={again}>
                        {trouble === 'expired' ? text.panel.reload : text.panel.retry}
                    </Button>
                )}
            </div>
        </Room>
    );
}
