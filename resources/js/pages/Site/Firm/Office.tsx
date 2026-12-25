import { ContactDetails } from '../../../components/site/ContactDetails';
import { LawyersSection, titleCls } from '../../../components/site/firmSections';
import { InnerHero } from '../../../components/site/InnerHero';
import PublicSiteIdentity, { type PublicIdentity } from '../../../components/site/PublicSiteIdentity';
import { usePublicSite } from '../../../components/site/publicSite';
import { Container } from '../../../components/site/ui';
import SiteLayout from '../../../layouts/SiteLayout';

/** Who the firm is: the responsible lawyer or firm, the published lawyers and the contact data. */
export default function Office({ publicIdentity }: { publicIdentity: PublicIdentity | null }) {
    const site = usePublicSite();
    return (
        <SiteLayout title="Escritório" description={`Responsável, inscrições na OAB e contato de ${site.name}.`}>
            <InnerHero title="Escritório" current="escritorio" text={`Informações sobre ${site.name}.`} />
            {publicIdentity && (
                <section className="pt-[clamp(3rem,6dvw,6rem)]">
                    <Container>
                        <h2 className={titleCls}>Identificação</h2>
                        <div className="mt-6 [&_p]:text-lg">
                            <PublicSiteIdentity identity={publicIdentity} />
                        </div>
                    </Container>
                </section>
            )}
            <LawyersSection lawyers={site.lawyers} />
            <ContactDetails site={site} />
        </SiteLayout>
    );
}
