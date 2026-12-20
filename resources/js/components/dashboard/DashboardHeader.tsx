const TIME_ZONE = 'America/Sao_Paulo';

/** Greeting by the hour in the firm's time zone: morning until 11:59, afternoon until 17:59, then evening. */
export function greetingFor(now: Date): string {
    const hour = Number(
        new Intl.DateTimeFormat('en-GB', { hour: '2-digit', hour12: false, timeZone: TIME_ZONE }).format(now),
    );
    if (hour >= 5 && hour < 12) return 'Bom dia';
    if (hour >= 12 && hour < 18) return 'Boa tarde';
    return 'Boa noite';
}

/** "Sábado, 20 de dezembro" in pt-BR. */
export function longDateFor(now: Date): string {
    const text = new Intl.DateTimeFormat('pt-BR', {
        weekday: 'long',
        day: 'numeric',
        month: 'long',
        timeZone: TIME_ZONE,
    }).format(now);
    return text.charAt(0).toUpperCase() + text.slice(1);
}

/** First name of a full name; empty when the user is unknown. */
export function firstNameOf(name: string | undefined): string {
    return name?.trim().split(/\s+/)[0] ?? '';
}

/** Greeting line and today's date. The page h1 comes from the layout; this is its lead-in. */
export default function DashboardHeader({ userName, firmName }: { userName?: string; firmName: string }) {
    const now = new Date();
    const first = firstNameOf(userName);

    return (
        <header className="mb-6">
            <p className="text-sm text-foreground-muted">
                {longDateFor(now)} · {firmName}
            </p>
            <p className="mt-1 text-xl font-semibold text-foreground sm:text-2xl">
                {greetingFor(now)}
                {first && `, ${first}`}
            </p>
        </header>
    );
}
