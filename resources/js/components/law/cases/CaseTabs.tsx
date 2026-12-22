import { Link } from '@inertiajs/react';

import { sharedTrail, Thumb } from '@/components/motion';
import { cn } from '@/components/ui';

type Tab = 'processo' | 'despesas' | 'honorarios';

interface Props {
    caseId: number;
    current: Tab;
    showExpenses?: boolean;
    showFees?: boolean;
}

const TAB =
    'ax-focus-ring relative rounded-t-control px-3.5 py-2.5 text-sm font-medium whitespace-nowrap transition-colors';

/** Case sub-pages as links (Processo, Despesas, Honorários); the current one carries `aria-current="page"`. */
export default function CaseTabs({ caseId, current, showExpenses = false, showFees = false }: Props) {
    const base = `/erp/juridico/cases/${caseId}`;
    const link = (tab: Tab, href: string, label: string) => (
        <Link
            href={href}
            aria-current={current === tab ? 'page' : undefined}
            className={cn(TAB, current === tab ? 'text-foreground' : 'text-foreground-muted hover:text-foreground')}
        >
            {label}
            {current === tab && (
                <Thumb
                    trail={sharedTrail('case-tabs')}
                    className="absolute inset-x-0 bottom-0 h-0.5 rounded-full bg-primary"
                />
            )}
        </Link>
    );
    return (
        <nav aria-label="Abas do processo" className="mb-6 flex gap-1 overflow-x-auto border-b border-border">
            {link('processo', base, 'Processo')}
            {showExpenses && link('despesas', `${base}/despesas`, 'Despesas')}
            {showFees && link('honorarios', `${base}/honorarios`, 'Honorários')}
        </nav>
    );
}
