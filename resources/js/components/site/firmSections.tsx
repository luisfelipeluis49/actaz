import { Link } from '@inertiajs/react';

import { areaHref, PORTAL_PATH, type PublicArea, type PublicSite } from './publicSite';
import { Button, Container, cx, type } from './ui';

/**
 * Sections of the pages that every firm gets. They show data that the firm has published and neutral wording about the
 * website itself: no claims, results or prices (Provimento OAB 205/2021).
 */

/** Section title. The type scale capitalises every word, which is wrong for a sentence in Portuguese. */
export const titleCls = cx(type.h4, 'text-ink-strong');

const section = 'pt-[clamp(3rem,6dvw,6rem)]';
const card = 'flex min-w-0 flex-col items-start gap-4 border-t-2 border-gold pt-6 [overflow-wrap:anywhere]';

export function AreaCards({ areas }: { areas: PublicArea[] }) {
    return (
        <ul className="mt-10 grid gap-x-10 gap-y-12 md:grid-cols-2 xl:grid-cols-3">
            {areas.map((area) => (
                <li key={area.slug} className={card}>
                    <h3 className={cx(type.h5, 'text-ink-strong')}>
                        <Link href={areaHref(area.slug)} className="hover:underline hover:underline-offset-4">
                            {area.title}
                        </Link>
                    </h3>
                    <p className="text-lg">{area.summary}</p>
                </li>
            ))}
        </ul>
    );
}

export function AreasSection({ areas }: { areas: PublicArea[] }) {
    if (areas.length === 0) return null;
    return (
        <section className={section}>
            <Container>
                <h2 className={titleCls}>Áreas de atuação</h2>
                <AreaCards areas={areas} />
            </Container>
        </section>
    );
}

export function LawyersSection({ lawyers }: { lawyers: PublicSite['lawyers'] }) {
    if (lawyers.length === 0) return null;
    return (
        <section className={section}>
            <Container>
                <h2 className={titleCls}>{lawyers.length === 1 ? 'Advocacia' : 'Equipe'}</h2>
                <ul className="mt-10 grid gap-x-10 gap-y-8 md:grid-cols-2 xl:grid-cols-3">
                    {lawyers.map((lawyer) => (
                        <li key={`${lawyer.registration} ${lawyer.name}`} className={cx(card, 'gap-1')}>
                            <p className={cx(type.h5, 'text-ink-strong')}>{lawyer.name}</p>
                            <p className="text-lg">{lawyer.registration}</p>
                        </li>
                    ))}
                </ul>
            </Container>
        </section>
    );
}

function Entrance({ title, text, href, label }: { title: string; text: string; href: string; label: string }) {
    return (
        <li className={card}>
            <h3 className={cx(type.h5, 'text-ink-strong')}>{title}</h3>
            <p className="text-lg">{text}</p>
            <Button href={href} variant="navy" className="mt-auto px-5">
                {label}
            </Button>
        </li>
    );
}

/** The ways to reach the firm. The forms are closed while the firm has not published who is responsible for the site. */
export function EntrancesSection({ hasForms }: { hasForms: boolean }) {
    return (
        <section className={section}>
            <Container>
                <h2 className={titleCls}>Como falar com o escritório</h2>
                <ul className="mt-10 grid gap-x-10 gap-y-12 md:grid-cols-2 xl:grid-cols-3">
                    <Entrance
                        title="Contato"
                        text={
                            hasForms
                                ? 'Veja os canais de atendimento ou envie sua mensagem.'
                                : 'Página de contato do escritório.'
                        }
                        href="/contato"
                        label="Entrar em contato"
                    />
                    {hasForms && (
                        <Entrance
                            title="Agendamento"
                            text="Peça uma data e um horário. A equipe confirma com você."
                            href="/agendamento"
                            label="Pedir um horário"
                        />
                    )}
                    <Entrance
                        title="Portal do Cliente"
                        text="Área reservada para quem já é cliente do escritório."
                        href={PORTAL_PATH}
                        label="Entrar no portal"
                    />
                </ul>
            </Container>
        </section>
    );
}
