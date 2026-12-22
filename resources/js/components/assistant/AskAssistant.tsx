import type { ReactNode } from 'react';

import { NavIcon } from '../../layouts/erp/NavIcons';
import { Button, type ButtonSize, type ButtonVariant } from '../ui';
import { useAssistant } from './context';
import type { AskContext } from './types';

type AskAssistantProps = {
    /** What is asked when the button is pressed. */
    prompt: string;
    /** What it is about. Without it, the case or contact on screen; `null` for neither. */
    context?: AskContext | null;
    /** The label. */
    children: ReactNode;
    size?: ButtonSize;
    variant?: ButtonVariant;
    className?: string;
};

/**
 * Hands a piece of work to the assistant from any page: the button becomes the task's card. Nothing
 * at all for users without the assistant, or while the firm has the AI switched off.
 */
export function AskAssistant({
    prompt,
    context,
    children,
    size = 'sm',
    variant = 'secondary',
    className,
}: AskAssistantProps) {
    const { ask, enabled } = useAssistant();
    if (!enabled) return null;
    return (
        <Button
            size={size}
            variant={variant}
            className={className}
            leadingIcon={<NavIcon name="sparkles" className="size-4" />}
            onClick={(event) => void ask(prompt, { context, origin: event.currentTarget })}
        >
            {children}
        </Button>
    );
}
