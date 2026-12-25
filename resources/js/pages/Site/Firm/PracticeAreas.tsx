import { AreaCards, titleCls } from '../../../components/site/firmSections';
import { InnerHero } from '../../../components/site/InnerHero';
import { usePublicSite } from '../../../components/site/publicSite';
import { Container } from '../../../components/site/ui';
import SiteLayout from '../../../layouts/SiteLayout';

/** The areas that the firm chose in its settings. Without any, the server answers 404. */
export default function PracticeAreas() {
    const { name, practice_areas: areas } = usePublicSite();
    return (
        <SiteLayout title="Áreas de Atuação" description={`Áreas de atuação de ${name}.`}>
            <InnerHero
                title="Áreas de Atuação"
                current="atuacao"
                text="Conheça os assuntos com que o escritório trabalha."
            />
            <section className="pt-[clamp(3rem,6dvw,6rem)]">
                <Container>
                    <h2 className={titleCls}>Assuntos atendidos</h2>
                    <AreaCards areas={areas} />
                </Container>
            </section>
        </SiteLayout>
    );
}
