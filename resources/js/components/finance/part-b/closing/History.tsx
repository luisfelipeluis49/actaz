import { closingText as text, monthName } from '../../../../i18n/month-closing';
import { EmptyState, Section } from '../../../ui';
import type { Closing } from './types';

function Item({ closing }: { closing: Closing }) {
    return (
        <li className="space-y-1 py-3 text-sm text-foreground">
            <p className="font-medium first-letter:uppercase">{monthName(closing.month)}</p>
            <p>{text.closedLine(closing.closed_by, closing.closed_at)}</p>
            {closing.reopened_at && (
                <>
                    <p>{text.reopenedLine(closing.reopened_by, closing.reopened_at)}</p>
                    <p className="[overflow-wrap:anywhere] text-foreground-muted">
                        {text.reason}: {closing.reopen_reason}
                    </p>
                </>
            )}
        </li>
    );
}

export function History({ history }: { history: Closing[] }) {
    return (
        <Section title={text.history}>
            {history.length === 0 ? (
                <EmptyState title={text.noHistory} />
            ) : (
                <ul className="divide-y divide-border">
                    {history.map((closing) => (
                        <Item key={`${closing.month} ${closing.closed_at}`} closing={closing} />
                    ))}
                </ul>
            )}
        </Section>
    );
}
