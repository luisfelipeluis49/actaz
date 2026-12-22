import type { SortDirection } from '../../../ui';
import { sumCents } from '../money';

/** A title that is late. The ids are left out when its case is not for this person. */
export type LateTitle = {
    title_id?: number;
    contact_id?: number | null;
    client_name: string | null;
    due_on: string;
    overdue_days: number;
    bucket: string;
    outstanding_cents: string;
    description: string;
    case_reference: string | null;
};
export type AgingPage = { firm: { name: string }; rows: LateTitle[]; totals: Record<string, string>; today: string };

/** The server puts one sentence in place of all it hides. */
export const isHidden = ({ description, case_reference }: LateTitle) => description === case_reference;

/** The ranges as the server names them, from recent to old, each one stronger than the one before. */
export const RANGES = [
    { key: '1–30', label: '1 a 30 dias', look: 'bg-danger/40' },
    { key: '31–60', label: '31 a 60 dias', look: 'bg-danger/60' },
    { key: '61–90', label: '61 a 90 dias', look: 'bg-danger/80' },
    { key: '>90', label: 'Mais de 90 dias', look: 'bg-danger' },
];

/** Who owes: the calls to make are to clients, not to titles. */
export type LateClient = {
    key: string;
    name: string;
    contactId: number | null;
    /** The oldest one first. */
    titles: LateTitle[];
    oldest: LateTitle;
    cents: string;
};

export function clientsOf(rows: LateTitle[]): LateClient[] {
    const groups = new Map<string, LateTitle[]>();
    for (const row of rows) {
        const key = String(row.contact_id ?? row.client_name);
        groups.set(key, [...(groups.get(key) ?? []), row]);
    }
    return [...groups].map(([key, own]) => {
        const titles = own.toSorted((one, other) => other.overdue_days - one.overdue_days);
        const [oldest] = titles;
        return {
            key,
            name: oldest.client_name ?? 'Cliente',
            contactId: oldest.contact_id ?? null,
            titles,
            oldest,
            cents: sumCents(titles.map((title) => title.outstanding_cents)),
        };
    });
}

export type Order = { by: 'days' | 'cents'; direction: SortDirection };

const compare = (one: string, other: string) =>
    Number(BigInt(one) > BigInt(other)) - Number(BigInt(one) < BigInt(other));

export function inOrder(clients: LateClient[], { by, direction }: Order): LateClient[] {
    const sign = direction === 'ascending' ? 1 : -1;
    const byDays = (one: LateClient, other: LateClient) => one.oldest.overdue_days - other.oldest.overdue_days;
    const byCents = (one: LateClient, other: LateClient) => compare(one.cents, other.cents);
    const [first, second] = by === 'days' ? [byDays, byCents] : [byCents, byDays];
    return clients.toSorted((one, other) => sign * (first(one, other) || second(one, other)));
}

export const daysText = (days: number) => (days === 1 ? '1 dia' : `${days} dias`);
