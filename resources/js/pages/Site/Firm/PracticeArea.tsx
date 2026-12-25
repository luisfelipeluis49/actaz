import { AreaCards, EntrancesSection, titleCls } from '../../../components/site/firmSections';
import { InnerHero } from '../../../components/site/InnerHero';
import type { PublicIdentity } from '../../../components/site/PublicSiteIdentity';
import { usePublicSite } from '../../../components/site/publicSite';
import { Container, cx, type } from '../../../components/site/ui';
import SiteLayout from '../../../layouts/SiteLayout';

type Props = { slug: string; title: string; summary: string; publicIdentity: PublicIdentity | null };

/** One published area: what the field of law covers, and how to reach the firm. */
export default function PracticeArea({ slug, title, summary, publicIdentity }: Props) {
    const { name, practice_areas: areas } = usePublicSite();
    const others = areas.filter((area) => area.slug !== slug);
    return (
        <SiteLayout title={title} description={`${title} em ${name}. ${summary}`}>
            <InnerHero title={title} current="atuacao" text={summary} />
            <section className="pt-[clamp(3rem,6dvw,6rem)]">
                <Container>
                    <p className={cx(type.body, 'max-w-prose')}>
                        Cada situação depende de análise individual. Para tratar do seu caso, fale com a equipe do
                        escritório.
                    </p>
                </Container>
            </section>
            <EntrancesSection hasForms={publicIdentity !== null} />
            {others.length > 0 && (
                <section className="pt-[clamp(3rem,6dvw,6rem)]">
                    <Container>
                        <h2 className={titleCls}>Outras áreas</h2>
                        <AreaCards areas={others} />
                    </Container>
                </section>
            )}
        </SiteLayout>
    );
}
