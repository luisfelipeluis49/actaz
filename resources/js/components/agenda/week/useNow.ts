import { useEffect, useState } from 'react';

const TICK_MS = 30_000;

const clock = new Intl.DateTimeFormat('en-CA', {
    timeZone: 'America/Sao_Paulo',
    hourCycle: 'h23',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
});

/** The office's clock, wherever the browser is. */
function read() {
    const parts = Object.fromEntries(clock.formatToParts(new Date()).map(({ type, value }) => [type, value]));
    return {
        day: `${parts.year}-${parts.month}-${parts.day}`,
        time: `${parts.hour}:${parts.minute}`,
        minutes: Number(parts.hour) * 60 + Number(parts.minute),
    };
}

/** The day and time in São Paulo, kept up to date while the page is open. */
export function useNow() {
    const [now, setNow] = useState(read);
    useEffect(() => {
        const timer = setInterval(() => setNow(read()), TICK_MS);
        return () => clearInterval(timer);
    }, []);
    return now;
}
