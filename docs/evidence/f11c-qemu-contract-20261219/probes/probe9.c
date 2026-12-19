#include <stdint.h>

static inline void outb(uint16_t p, uint8_t v){__asm__ volatile("outb %0,%1"::"a"(v),"Nd"(p));}
static inline uint8_t inb(uint16_t p){uint8_t v;__asm__ volatile("inb %1,%0":"=a"(v):"Nd"(p));return v;}
static inline void iodelay(void){outb(0x80,0);}
static inline void cli(void){__asm__ volatile("cli");}
static inline void sti(void){__asm__ volatile("sti");}

static void com1_init(void){outb(0x3f9,0);outb(0x3fb,0x80);outb(0x3f8,12);outb(0x3f9,0);outb(0x3fb,0x03);outb(0x3fa,0xC7);outb(0x3fc,0x0B);}
static void putc_(char c){while(!(inb(0x3fd)&0x20));outb(0x3f8,c);}
static void puts_(const char*s){while(*s)putc_(*s++);}
static void phex(uint8_t v){const char*h="0123456789ABCDEF";putc_(h[v>>4]);putc_(h[v&0xf]);}
static void pph_(uint8_t v){puts_(" ");phex(v);}
static int ibf_free(void){for(int i=0;i<200000;i++){if(!(inb(0x64)&2))return 1;iodelay();}return 0;}
static int obf_wait(void){for(int i=0;i<200000;i++){if(inb(0x64)&1)return 1;iodelay();}return 0;}
static void wcmd(uint8_t c){ibf_free();outb(0x64,c);}
static void wpar(uint8_t c){ibf_free();outb(0x60,c);}
static void flush(const char*tag){
	puts_("FLUSH ");puts_(tag);
	for(int i=0;i<16;i++){if(!(inb(0x64)&1))break;uint8_t s=inb(0x64);uint8_t d=inb(0x60);puts_(" drain");pph_(d);puts_("/st");phex(s);iodelay();}
	putc_('\n');
}
extern volatile uint32_t g_irq1, g_irq12;
extern volatile uint8_t g_ring1[256], g_ring12[256];
extern volatile uint32_t g_ring1_idx, g_ring12_idx;
struct idte{uint16_t lo,sel;uint8_t zero,type;uint16_t hi;}__attribute__((packed));
static struct idte idt[256] __attribute__((aligned(16)));
struct idtr{uint16_t lim;uint32_t base;}__attribute__((packed));
extern void stub_irq1(void);
extern void stub_irq12(void);
static void idt_set(int n,void*h){idt[n].lo=(uint32_t)h&0xffff;idt[n].sel=0x08;idt[n].zero=0;idt[n].type=0x8E;idt[n].hi=(uint32_t)h>>16;}
static void pic_init(void){
	outb(0x21,0xFF);outb(0xA1,0xFF);
	outb(0x20,0x11);iodelay();outb(0x21,0x20);iodelay();outb(0x21,0x04);iodelay();outb(0x21,0x01);iodelay();
	outb(0xA0,0x11);iodelay();outb(0xA1,0x28);iodelay();outb(0xA1,0x02);iodelay();outb(0xA1,0x01);iodelay();
	outb(0x21,0xF9);outb(0xA1,0xEF);
}
static void wctr(uint8_t v){puts_("CTR");pph_(v);wcmd(0x60);wpar(v);putc_('\n');}
static int auxwait(uint32_t n){for(uint32_t i=0;i<2000000u;i++){if(g_ring12_idx>=n)return 1;}return 0;}
static void a4(uint8_t b){wcmd(0xD4);wpar(b);}
static void leg_cmd(const char*tag,uint8_t b,uint32_t expect){
	uint32_t i0=g_ring12_idx;
	a4(b);
	int ok=expect?auxwait(i0+expect):1;
	puts_("CMD ");puts_(tag);phex(b);
	if(!ok)puts_(" !TO");
	for(uint32_t i=i0;i<g_ring12_idx&&i<i0+12;i++){pph_(g_ring12[i]);}
	putc_('\n');
}
static void mpar(uint8_t b){a4(b);uint32_t i0=g_ring12_idx;auxwait(i0+1);}

int main_dummy(void){return 0;}

void probe_main(void){
	com1_init();
	cli();
	puts_("I8042-PROBE9 BEGIN\n");
	flush("initial");
	wctr(0x70);
	wctr(0x43);
	idt_set(0x21,(void*)stub_irq1);
	idt_set(0x2C,(void*)stub_irq12);
	struct idtr r={sizeof(idt)-1,(uint32_t)idt};
	__asm__ volatile("lidt %0"::"m"(r));
	pic_init();
	sti();
	flush("arm");
	/* mouse reset for clean state */
	leg_cmd("ff-reset",0xFF,3);
	/* ALPS e6 rpt */
	puts_("ALPS-E6RPT\n");
	leg_cmd("e8",0xE8,1); mpar(0x00);
	leg_cmd("e6",0xE6,1); leg_cmd("e6",0xE6,1); leg_cmd("e6",0xE6,1);
	leg_cmd("e9",0xE9,4);
	/* ALPS e7 rpt */
	puts_("ALPS-E7RPT\n");
	leg_cmd("e8",0xE8,1); mpar(0x00);
	leg_cmd("e7",0xE7,1); leg_cmd("e7",0xE7,1); leg_cmd("e7",0xE7,1);
	leg_cmd("e9",0xE9,4);
	/* ALPS ec rpt (enter wrap?) */
	puts_("ALPS-ECRPT\n");
	leg_cmd("e8",0xE8,1); mpar(0x00);
	leg_cmd("ec",0xEC,1); leg_cmd("ec",0xEC,1); leg_cmd("ec",0xEC,1);
	leg_cmd("e9",0xE9,4);
	/* exit command mode: EA */
	leg_cmd("ea-exit",0xEA,1);
	/* ps2pp leg post-alps */
	puts_("PS2PP\n");
	leg_cmd("e8",0xE8,1); mpar(0x00);
	leg_cmd("e6",0xE6,1); leg_cmd("e6",0xE6,1); leg_cmd("e6",0xE6,1);
	leg_cmd("e9",0xE9,4);
	/* trackpoint e2 */
	leg_cmd("e2-tp",0xE2,2);
	/* f6 + ff */
	leg_cmd("f6",0xF6,1);
	leg_cmd("ff",0xFF,3);
	/* IMEX ladder */
	puts_("IMEX\n");
	leg_cmd("f3",0xF3,1); mpar(200);
	leg_cmd("f3",0xF3,1); mpar(100);
	leg_cmd("f3",0xF3,1); mpar(80);
	leg_cmd("f2",0xF2,2);
	leg_cmd("f3",0xF3,1); mpar(200);
	leg_cmd("f3",0xF3,1); mpar(200);
	leg_cmd("f3",0xF3,1); mpar(80);
	leg_cmd("f2",0xF2,2);
	cli();
	puts_("auxbytes=");phex((uint8_t)(g_ring12_idx>255?255:g_ring12_idx));putc_('\n');
	puts_("I8042-PROBE9 END\n");
	outb(0x501,0x31);
	for(;;);
}
