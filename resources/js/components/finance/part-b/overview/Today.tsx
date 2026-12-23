import { financeOverviewText as text } from '../../../../i18n/financeOverview';
import { HomeRow, QuietEmpty } from '../../../dashboard/HomeRow';
import { cn, Section } from '../../../ui';
import { shortDate } from '../dates';
import { money } from '../money';
import type { OverviewPage, PendingAccount } from './types';

const TITLES_URL = '/erp/financeiro/titulos';

type Task = { key: string; href: string; title: string; detail: string; mark: string };

const reconciliationHref = ({ account_id: account, first_month: from, last_month: until }: PendingAccount) =>
    `/erp/financeiro/conciliacao?account_id=${account}&from=${from}&until=${until}`;

function titleTasks({ payable, receivable, today, soon }: OverviewPage): (Task | false)[] {
    return [
        payable.overdue_count > 0 && {
            key: 'payable-overdue',
            href: `${TITLES_URL}?kind=pagar&overdue=true`,
            title: text.payablesOverdue(payable.overdue_count),
            detail: money(payable.overdue_cents),
            mark: 'bg-danger',
        },
        payable.soon_count > 0 && {
            key: 'payable-soon',
            href: `${TITLES_URL}?kind=pagar&due_from=${today}&due_until=${soon}`,
            title: text.payablesSoon(payable.soon_count),
            detail: `${money(payable.soon_cents)} · ${text.payablesSoonDetail(shortDate(soon, today))}`,
            mark: 'bg-warning',
        },
        receivable.overdue_count > 0 && {
            key: 'receivable-overdue',
            href: '/erp/financeiro/inadimplencia',
            title: text.receivablesOverdue(receivable.overdue_count),
            detail: `${money(receivable.overdue_cents)} · ${text.receivablesOverdueDetail}`,
            mark: 'bg-danger',
        },
    ];
}

function tasksOf(page: OverviewPage): Task[] {
    const lines = page.pending_lines.map((account) => ({
        key: `lines-${account.account_id}`,
        href: reconciliationHref(account),
        title: text.lines(account.pending_count),
        detail: account.account_name,
        mark: 'bg-accent',
    }));
    return [...titleTasks(page).filter((task): task is Task => task !== false), ...lines];
}

/** What needs someone today, the most pressing first; each line opens where it is done. */
export function Today(page: OverviewPage) {
    const tasks = tasksOf(page);
    return (
        <Section title={text.today}>
            {tasks.length === 0 ? (
                <QuietEmpty>{text.allClear}</QuietEmpty>
            ) : (
                <ul className="divide-y divide-border">
                    {tasks.map(({ key, href, title, detail, mark }) => (
                        <HomeRow
                            key={key}
                            href={href}
                            title={title}
                            detail={detail}
                            lead={<span aria-hidden="true" className={cn('size-2.5 shrink-0 rounded-full', mark)} />}
                        />
                    ))}
                </ul>
            )}
        </Section>
    );
}
