import { CtaBand, InnerHero, Testimonial, ValuesSection } from '../../components/site/sections';
import { Container, CroppedImage, cx, Eyebrow, Line, type } from '../../components/site/ui';
import divider131 from '../../../images/site/divider-131.svg';
import dividerVertical from '../../../images/site/divider-vertical-826.svg';
import modern1 from '../../../images/site/office-modern-1.png';
import modern2 from '../../../images/site/office-modern-2.png';
import officeStatue from '../../../images/site/office-statue.png';
import welcome from '../../../images/site/office-welcome.png';
import SiteLayout from '../../layouts/SiteLayout';

const vision = [
    'Consolidar nossa posição como o escritório de advocacia referência em direito empresarial no Brasil, sendo a primeira escolha para empresas que buscam não apenas segurança jurídica, mas um crescimento exponencial e sustentável. Almejamos liderar a transformação do mercado através da inovação contínua em tecnologia e processos, estabelecendo novos padrões de excelência e agilidade.',
    'Queremos ser reconhecidos nacionalmente por nossa capacidade de antecipar tendências e gerar resultados mensuráveis, construindo um legado de sucesso e confiança que impacta positivamente todo o ecossistema de negócios.',
];

const mission = [
    'Nossa missão é atuar como verdadeiros parceiros estratégicos, oferecendo soluções jurídicas integrais que combinam profundo conhecimento técnico e uma aguçada visão de negócios. Mergulhamos na realidade de cada cliente para entregar um atendimento personalizado e proativo, coordenando nossas diversas áreas de especialização para suprir todas as suas necessidades.',
    'Utilizamos a tecnologia e a inovação para otimizar processos e garantir máxima eficiência, sempre pautados pela integridade e transparência para proteger o patrimônio, mitigar riscos e impulsionar os resultados de cada empresa que confia em nosso trabalho.',
];

function Paragraphs({ items, className }: { items: string[]; className?: string }) {
    return (
        <div className={cx(type.body, 'flex flex-col gap-[1.3em]', className)}>
            {items.map((p) => (
                <p key={p.slice(0, 24)}>{p}</p>
            ))}
        </div>
    );
}

export default function Office() {
    return (
        <SiteLayout
            title="Escritório"
            description="Conheça a Gammaro & Gonçalves: advocacia empresarial com visão de negócios, tecnologia e atendimento personalizado."
        >
            <InnerHero title="Escritório" current="escritorio" />

            {/* Sobre nós */}
            <section className="pt-20 xl:pt-[9.375dvw]">
                <Container>
                    <div className="grid items-center gap-12 lg:grid-cols-[minmax(0,27.45dvw)_auto_minmax(0,43.49dvw)] lg:gap-[3.906dvw] xl:pl-[4.792dvw] 2xl:gap-[7.812dvw]">
                        <div className="flex flex-col gap-5">
                            <Eyebrow>Sobre nós</Eyebrow>
                            <h2 className={type.h1}>Abolimos o procedimento pré-histórico de arquivos em papel</h2>
                        </div>
                        <img
                            src={dividerVertical}
                            alt=""
                            aria-hidden
                            className="hidden h-[76.53dvh] w-[0.09375rem] lg:block"
                        />
                        <CroppedImage
                            src={officeStatue}
                            alt="Estátua da justiça segurando a balança"
                            frame={[835, 699]}
                            crop={[308.346, 237, 1143.346, 1389]}
                            flip
                            className="rounded-r-[5.208dvw]"
                        />
                    </div>
                    <Paragraphs
                        className="mx-auto mt-16 max-w-[69.95dvw] text-center xl:mt-[5.625dvw]"
                        items={[
                            'Gammaro & Gonçalves é um escritório de advocacia com visão de negócios e foco em resultados, especializado em desenvolver soluções personalizadas para empresas de diversos seguimentos da economia nacional. Nossa equipe de advogados é preparada para oferecer o melhor para os clientes, trabalhando de forma coordenada entre as diversas áreas do direito para suprir integralmente as necessidades jurídicas das empresas.',
                            'O escritório trabalha com as melhores ferramentas tecnológicas da atualidade, para proporcionar maior comodidade para seus clientes, utilizando sistema virtual com senha individual, possibilitando que o cliente tenha acesso aos andamentos e cópias processuais quando e onde desejar, já que o sistema de informações está inserido no armazenamento cloud.',
                        ]}
                    />
                </Container>
            </section>

            <ValuesSection />

            {/* Boas-vindas */}
            <section className="pb-20 xl:pb-[9.375dvw]">
                <Container>
                    <div className="grid items-center gap-12 md:grid-cols-[21.09dvw_1fr] xl:gap-[7.812dvw]">
                        <CroppedImage
                            src={welcome}
                            alt="Foto de uma das sócias do escritório"
                            frame={[405, 418]}
                            crop={[41, 0, 446, 646]}
                            className="rounded-[1.25rem]"
                        />
                        <div className="flex flex-col gap-5">
                            <Eyebrow>Mensagem de Boas-vindas</Eyebrow>
                            <h2 className={cx(type.h1, 'max-w-[41.2dvw]')}>
                                Olá Pessoal, Bem-vindos à Gammaro &amp; Gonçalves
                            </h2>
                        </div>
                    </div>
                    <Paragraphs
                        className="mt-16 xl:mt-[5.26dvw]"
                        items={[
                            'Seja muito bem-vindo(a) à Gammaro & Gonçalves. Mais do que um escritório de advocacia, somos parceiros estratégicos com uma profunda visão de negócios, prontos para entender a realidade da sua empresa. Acreditamos que o sucesso jurídico e o crescimento empresarial caminham juntos, por isso nosso compromisso é oferecer soluções personalizadas e de alta performance. Aqui, cada passo é cuidadosamente planejado para garantir sua total segurança e impulsionar os resultados que você almeja, sempre com máxima excelência e dedicação em cada detalhe do nosso trabalho.',
                            'Convidamos você a explorar nosso ambiente digital e a descobrir como a inovação e a tecnologia estão no centro de tudo o que fazemos. Nossa estrutura foi desenhada para oferecer agilidade, transparência e acesso facilitado às informações, garantindo sua comodidade e controle. Nossa equipe multidisciplinar está preparada para atuar de forma integrada, oferecendo um suporte jurídico completo que protege e alavanca seus interesses. Conte conosco para construir uma parceria sólida, duradoura e de muito sucesso.',
                        ]}
                    />
                </Container>
            </section>

            <CtaBand />

            {/* Visão e Missão */}
            <section className="py-20 xl:py-[9.375dvw]">
                <Container className="grid gap-16 md:grid-cols-2 xl:gap-[13.75dvw]">
                    {[
                        { title: 'Visão', items: vision },
                        { title: 'Missão', items: mission },
                    ].map((block) => (
                        <div key={block.title} className="flex gap-[3.125rem]">
                            <Line src={divider131} className="mt-[3.125rem] hidden w-[6.823dvw] shrink-0 sm:block" />
                            <div className="flex flex-col gap-[1.875rem]">
                                <h2 className={type.h1}>{block.title}</h2>
                                <Paragraphs items={block.items} className="max-w-[25.26dvw]" />
                            </div>
                        </div>
                    ))}
                </Container>
            </section>

            {/* Modernização */}
            <section className="pb-20">
                <Container className="grid gap-12 xl:grid-cols-[1fr_42.71dvw] xl:gap-0">
                    <CroppedImage
                        src={modern1}
                        alt="Martelo de juiz sobre a mesa"
                        frame={[1131, 634]}
                        crop={[197, 77, 1343, 895]}
                        className="rounded-[1rem]"
                    />
                    <div className="flex flex-col gap-5 xl:pt-[5.677dvw] xl:pl-10">
                        <Eyebrow>Modernização</Eyebrow>
                        <h2 className={type.h1}>
                            Em nosso escritório fazemos uso das mais modernas ferramentas Agilizando os processos
                        </h2>
                    </div>
                </Container>
                <Container className="mt-12 grid items-center gap-12 lg:grid-cols-[45.73dvw_1fr] xl:mt-[4.688dvw]">
                    <Paragraphs
                        items={[
                            'Abolimos o procedimento pré-histórico de arquivos em papel, substituindo-os pelo sistema virtual, razão pela qual o cliente poderá solicitar as cópias dos processos via e-mail, caso tenha dificuldade com nosso sistema interativo, recebendo-as minutos após sua solicitação.',
                            'Nossos clientes recebem boletins diários com as notícias jurídicas que possam interessar, sendo informados das principais decisões judiciais relevantes para as empresas nacionais e multinacionais.',
                            'O reconhecimento da excelência na prestação do serviço é princípio basilar do nosso escritório, por esse motivo trabalhamos pela satisfação total dos nossos clientes.',
                        ]}
                    />
                    <CroppedImage
                        src={modern2}
                        alt="Tecnologia jurídica"
                        frame={[485, 392]}
                        crop={[20, 148, 510, 767]}
                        className="justify-self-end rounded-[1rem]"
                    />
                </Container>
            </section>

            <Testimonial />
        </SiteLayout>
    );
}
