import { useConfirm } from '@/components/ui';

import { closingDateText as text } from '../../../i18n/case-access';

/** The same day five years earlier, as `yyyy-MM-dd`. */
const fiveYearsBefore = (day: string) => `${Number(day.slice(0, 4)) - 5}${day.slice(4)}`;

/** Whether the 5 years of retention that start on `day` are over, so the data goes in the next night. */
export const retentionIsOver = (day: string, today: string) => day !== '' && day < fiveYearsBefore(today);

/** Asks before a closing date is saved that ends the retention at once. */
export function useOldClosingDate() {
    const confirm = useConfirm();
    return () =>
        confirm({
            title: text.oldTitle,
            description: text.oldHint,
            confirmLabel: text.oldConfirm,
            tone: 'danger',
        });
}
