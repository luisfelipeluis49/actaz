/** Reminder days count from the due date: negative before it, positive after. */

export const MAX_REMINDERS = 5;
export const MAX_DISTANCE = 30;
export const USUAL_DAYS = [-2, 3, 7, 15, 30];

export function dayLabel(offset: number): string {
    if (offset === 0) return 'no vencimento';
    const days = Math.abs(offset) === 1 ? '1 dia' : `${Math.abs(offset)} dias`;
    return offset < 0 ? `${days} antes` : `${days} depois`;
}

/** The days in order, each once. */
export const withDay = (days: number[], day: number) => [...new Set([...days, day])].sort((a, b) => a - b);

/** The zones a client in Brazil can be in, by the city people know. */
export const ZONES = [
    ['America/Sao_Paulo', 'Brasília'],
    ['America/Manaus', 'Manaus'],
    ['America/Cuiaba', 'Cuiabá'],
    ['America/Campo_Grande', 'Campo Grande'],
    ['America/Porto_Velho', 'Porto Velho'],
    ['America/Boa_Vista', 'Boa Vista'],
    ['America/Belem', 'Belém'],
    ['America/Fortaleza', 'Fortaleza'],
    ['America/Recife', 'Recife'],
    ['America/Bahia', 'Salvador'],
    ['America/Rio_Branco', 'Rio Branco'],
    ['America/Noronha', 'Fernando de Noronha'],
].map(([value, label]) => ({ value, label }));

/** The usual zones, and the one already chosen when it is another. */
export const zonesWith = (zone: string) =>
    ZONES.some(({ value }) => value === zone) ? ZONES : [...ZONES, { value: zone, label: zone.replaceAll('_', ' ') }];
