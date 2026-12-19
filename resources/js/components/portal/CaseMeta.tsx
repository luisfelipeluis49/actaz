import { portalStrings } from '../../i18n/portal';
import { cn } from '../ui';

interface Props {
    caseNumber: string | null;
    court: string | null;
    statusLabel: string;
    className?: string;
}

/** Case number, court and status line shared by the portal case list and the case page. */
export function CaseMeta({ caseNumber, court, statusLabel, className }: Props) {
    return (
        <div className={cn('flex flex-wrap gap-x-4 gap-y-1 text-foreground-muted', className)}>
            {caseNumber && (
                <span>
                    {portalStrings.cases.caseNumberLabel}:{' '}
                    <strong className="font-mono text-foreground tabular-nums">{caseNumber}</strong>
                </span>
            )}
            {court && (
                <span>
                    {portalStrings.cases.courtLabel}: {court}
                </span>
            )}
            <span>
                {portalStrings.cases.statusLabel}: <strong className="text-foreground">{statusLabel}</strong>
            </span>
        </div>
    );
}
