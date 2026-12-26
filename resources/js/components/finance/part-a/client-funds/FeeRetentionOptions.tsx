import { clientFundsText as text } from '../../../../i18n/client-funds';
import { formatFinanceCents } from '../../../../i18n/finance-money.js';
import { checkboxClass, optionClass } from '../shared';
import type { StatementBuilder } from './useStatementBuilder';

const wide = 'sm:col-span-2 lg:col-span-4';

function FreeStandingConfirm({ builder }: { builder: StatementBuilder }) {
    const { statementForm: form } = builder;
    return (
        <label className={`${optionClass} ${wide}`}>
            <input
                className={checkboxClass}
                type="checkbox"
                checked={form.data.confirm_free_standing_fee_retention}
                onChange={(event) => form.setData('confirm_free_standing_fee_retention', event.target.checked)}
            />
            <span>{text.confirmFreeStanding}</span>
        </label>
    );
}

/** What a kept fee settles: the open fee titles of the client, or a confirmation that there is none. */
export function FeeRetentionOptions({ builder }: { builder: StatementBuilder }) {
    const { fees, feeTitlesForSelection, picked, statementForm: form } = builder;
    if (fees === 0n || picked.length === 0) return null;
    if (feeTitlesForSelection.length === 0) return <FreeStandingConfirm builder={builder} />;
    const toggle = (id: number, checked: boolean) => {
        const others = form.data.fee_title_ids.filter((item) => item !== id);
        const next = checked ? [...others, id] : others;
        form.setData('fee_title_ids', next);
        if (next.length) form.setData('confirm_free_standing_fee_retention', false);
    };
    return (
        <fieldset className={`space-y-2 ${wide}`}>
            <legend className="font-medium text-foreground">{text.retentionTitles}</legend>
            <div className="grid gap-2 sm:grid-cols-2">
                {feeTitlesForSelection.map((title) => (
                    <label key={title.id} className={optionClass}>
                        <input
                            className={checkboxClass}
                            type="checkbox"
                            checked={form.data.fee_title_ids.includes(title.id)}
                            onChange={(event) => toggle(title.id, event.target.checked)}
                        />
                        <span>
                            {text.feeTitleLabel(title.id)} · {formatFinanceCents(title.outstanding_cents)}
                        </span>
                    </label>
                ))}
            </div>
        </fieldset>
    );
}
