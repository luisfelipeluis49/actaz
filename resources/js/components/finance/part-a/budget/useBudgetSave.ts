import { useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { useSingleFlight } from '../../../../lib/useSingleFlight';
import { UNCLEAR_AMOUNT } from '../../part-b/money';
import { onRequestFailure } from '../../part-b/request-failure';
import { cellId } from './BudgetGrid';
import { type BudgetLine, type Category, keyFor, serializeLines, unclearCells } from './budget-math';

export type Flight = ReturnType<typeof useSingleFlight>;
export type Values = Record<string, string>;
/** A line as it was sent: the server names a refused one by its position. */
type SentLine = { key: string; text: string | undefined };
type Target = { budgetId: number | undefined; year: number; lines: BudgetLine[] };

export const SAVE_FAILED = 'Não foi possível falar com o servidor. Tente salvar de novo.';

/** Moves to a cell, out from under the category column that stays at the left. */
function showCell(key: string) {
    const cell = document.getElementById(cellId(key));
    cell?.focus({ preventScroll: true });
    cell?.scrollIntoView?.({ block: 'nearest', inline: 'center' });
}

function lineOf<T>(name: string, sent: T[]): T | undefined {
    const position = /^lines\.(\d+)\./.exec(name)?.[1];
    return position === undefined ? undefined : sent[Number(position)];
}

/** Takes the person to the first cell the server refused. */
function showRefused(errors: Values, keys: string[]) {
    const first = Object.keys(errors)
        .map((name) => lineOf(name, keys))
        .find((key) => key !== undefined);
    if (first) showCell(first);
}

/**
 * Puts each refusal of the server at its cell, for as long as the cell holds the text that was refused.
 * One that has no cell on screen is told under the grid.
 */
function readRefusals(errors: Values, sent: SentLine[], rows: Category[], values: Values) {
    const onScreen = new Set(rows.map((category) => String(category.id)));
    const cells: Values = {};
    const loose: string[] = [];
    for (const [name, message] of Object.entries(errors)) {
        const line = lineOf(name, sent);
        if (!line || !onScreen.has(line.key.split(':')[0])) loose.push(message);
        else if (values[line.key] === line.text) cells[line.key] = message;
    }
    return { cells, loose };
}

/** Sends the grid, one save or copy at a time, and keeps what was sent to read the answer. */
function useGridPost({ budgetId, year, lines }: Target, flight: Flight) {
    const form = useForm({});
    const [sent, setSent] = useState<SentLine[]>([]);
    const [failed, setFailed] = useState(false);
    const post = (rows: Category[], values: Values) =>
        void flight.run((done) => {
            const payload = serializeLines(rows, values, lines);
            const keys = payload.map((line) => keyFor(line.category_id, line.month));
            setSent(keys.map((key) => ({ key, text: values[key] })));
            setFailed(false);
            form.clearErrors();
            form.transform(() => ({ budget_id: budgetId, year, lines: payload }));
            form.post('/erp/financeiro/orcamento', {
                preserveScroll: true,
                ...onRequestFailure(() => setFailed(true)),
                onError: (errors: Values) => showRefused(errors, keys),
                onFinish: done,
            });
        });
    return { post, sent, failed, errors: form.errors as Values, saving: form.processing };
}

/** Everything the grid needs to save and to say why it did not. */
export function useBudgetSave(target: Target, rows: Category[], values: Values, flight: Flight) {
    const { post, sent, failed, errors, saving } = useGridPost(target, flight);
    const [marked, setMarked] = useState<string[]>([]);
    const unclear = unclearCells(rows, values);
    const refused = readRefusals(errors, sent, rows, values);
    const problems: Values = { ...refused.cells };
    for (const key of marked.filter((found) => unclear.includes(found))) problems[key] = UNCLEAR_AMOUNT;
    const save = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        setMarked(unclear);
        if (unclear.length > 0) showCell(unclear[0]);
        else post(rows, values);
    };
    return { save, saving, problems, loose: failed ? [...refused.loose, SAVE_FAILED] : refused.loose };
}
