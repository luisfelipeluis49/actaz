import { router } from '@inertiajs/react';
import { useState } from 'react';

import { financeText as text } from '../../../../i18n/finance';
import { FormField, Input } from '../../../ui';
import { today } from '../dates';
import { FormDialog } from '../forms/FormDialog';
import { LEDGER_URL } from '../ledger-types';

/** Asks for the months and opens the report. */
export function BookDialog({ onClose }: { onClose: () => void }) {
    const month = today().slice(0, 7);
    const [range, setRange] = useState({ from: month, until: month });
    const errors = range.from > range.until ? { until: text.ui.invalidRange } : {};
    const open = () => router.visit(`${LEDGER_URL}/livro-caixa?${new URLSearchParams(range)}`);
    return (
        <FormDialog
            title={text.book}
            description={text.ui.bookDescription}
            form={{ data: range, errors: {}, processing: false }}
            onSubmit={open}
            onClose={onClose}
            submitLabel="Abrir Livro-Caixa"
            disabled={Boolean(errors.until)}
        >
            <FormField label="De">
                <Input
                    type="month"
                    value={range.from}
                    onChange={(event) => setRange({ ...range, from: event.target.value })}
                    required
                />
            </FormField>
            <FormField label="Até" error={errors.until}>
                <Input
                    type="month"
                    value={range.until}
                    onChange={(event) => setRange({ ...range, until: event.target.value })}
                    required
                />
            </FormField>
        </FormDialog>
    );
}
