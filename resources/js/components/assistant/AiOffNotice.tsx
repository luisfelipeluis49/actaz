import { Link } from '@inertiajs/react';

import { type AiOff, aiOffSentence, aiOffText } from '../../i18n/ai-off';
import { buttonClasses } from '../ui';
import { useAssistantState } from './context';

type Props = {
    as?: 'h2' | 'h3';
    className?: string;
    /** What the page was told. Without it, what the panel was told. */
    off?: AiOff | null;
};

/** The AI is off: what is missing, and the page to fix it when this person may open it. */
export function NotConfigured({ as: Heading = 'h3', className, off }: Props) {
    const known = useAssistantState((state) => state.aiOff);
    const why = off ?? known;
    return (
        <div className={className} data-assistant="off" data-reason={why?.reason}>
            <Heading className="text-sm font-medium text-foreground">{aiOffText.title}</Heading>
            <p className="mt-1.5 max-w-[46rem] text-[0.8125rem] leading-5 text-pretty text-foreground-muted">
                {aiOffSentence(why)}
            </p>
            {why?.href && (
                <Link href={why.href} className={buttonClasses('secondary', 'sm', 'mt-4')}>
                    {aiOffText.link}
                </Link>
            )}
        </div>
    );
}
