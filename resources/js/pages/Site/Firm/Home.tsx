import { AreasSection, EntrancesSection, LawyersSection } from '../../../components/site/firmSections';
import type { PublicIdentity } from '../../../components/site/PublicSiteIdentity';
import PublicSiteIdentity from '../../../components/site/PublicSiteIdentity';
import { PORTAL_PATH, type PublicSite, usePublicSite } from '../../../components/site/publicSite';
import { Button, Container, cx, type } from '../../../components/site/ui';
import SiteLayout, { SiteHeader } from '../../../layouts/SiteLayout';

type Props = { publicIdentity: PublicIdentity | null };

const list = new Intl.ListFormat('pt-BR', { type: 'conjunction' });

/** What the firm is, in its own data: the areas that it chose, or nothing but the profession. */
function presentation({ practice_areas: areas }: PublicSite) {
    if (areas.length === 0) return 'Escritório de advocacia.';
    return `Escritório de advocacia com atuação em ${list.format(areas.map((area) => area.title))}.`;
}

function Hero({ site, publicIdentity }: Props & { site: PublicSite }) {
    return (
        <section className="rounded-b-[1rem] bg-navy pb-[clamp(4rem,8dvw,8rem)] text-white">
            <SiteHeader current="home" />
            <Container className="mt-[clamp(3rem,7dvw,7rem)] flex flex-col items-start gap-8">
                <h1 className={cx(type.display2, 'max-w-[20ch] [overflow-wrap:anywhere]')}>{site.name}</h1>
                <p className={cx(type.body, 'max-w-prose')}>{presentation(site)}</p>
                {publicIdentity && <PublicSiteIdentity identity={publicIdentity} />}
                <div className="flex flex-wrap items-center gap-x-8 gap-y-5">
                    <Button href="/contato">Entrar em contato</Button>
                    <a href={PORTAL_PATH} className="text-lg underline underline-offset-4 hover:text-gold-on-navy">
                        Portal do Cliente
                    </a>
                </div>
            </Container>
        </section>
    );
}

/** The home page of every firm but the demo firm. */
export default function Home({ publicIdentity }: Props) {
    const site = usePublicSite();
    return (
        <SiteLayout title="Home" description={`${site.name}. ${presentation(site)}`}>
            <Hero site={site} publicIdentity={publicIdentity} />
            <AreasSection areas={site.practice_areas} />
            <LawyersSection lawyers={site.lawyers} />
            <EntrancesSection hasForms={publicIdentity !== null} />
        </SiteLayout>
    );
}
