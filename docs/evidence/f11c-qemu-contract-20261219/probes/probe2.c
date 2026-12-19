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

static int ibf_free(void){for(int i=0;i<4000000;i++){if(!(inb(0x64)&2))return 1;iodelay();}return 0;}
static int obf_wait(void){for(int i=0;i<8000000;i++){if(inb(0x64)&1)return 1;iodelay();}return 0;}
static void wcmd(uint8_t c){ibf_free();outb(0x64,c);}
static void wpar(uint8_t c){ibf_free();outb(0x60,c);}
static void rdlog(uint8_t n){
	for(uint8_t i=0;i<n;i++){
		if(!obf_wait()){puts_(" TIMEOUT");return;}
		uint8_t s=inb(0x64), d=inb(0x60);
		pph_(d);puts_("/st");phex(s);
	}
}
static void cmd(const char*tag,uint8_t c,uint8_t rn){puts_("CMD ");puts_(tag);pph_(c);wcmd(c);if(rn)rdlog(rn);putc_('\n');}
static void cmdp(const char*tag,uint8_t c,uint8_t p,uint8_t rn){puts_("CMDP ");puts_(tag);pph_(c);wcmd(c);pph_(p);wpar(p);if(rn)rdlog(rn);putc_('\n');}
static void dev1(const char*tag,uint8_t b,uint8_t rn){puts_("AUX ");puts_(tag);pph_(b);wcmd(0xD3);wpar(b);if(rn)rdlog(rn);putc_('\n');}
static void kbd1(const char*tag,uint8_t b,uint8_t rn){puts_("KBD ");puts_(tag);pph_(b);wpar(b);if(rn)rdlog(rn);putc_('\n');}
static void flush(const char*tag){
	puts_("FLUSH ");puts_(tag);
	for(int i=0;i<16;i++){if(!(inb(0x64)&1))break;uint8_t s=inb(0x64);uint8_t d=inb(0x60);puts_(" drain");pph_(d);puts_("/st");phex(s);iodelay();}
	putc_('\n');
}

/* ---- interrupt plumbing (see probe2_asm.S for stubs) ---- */
extern volatile uint32_t g_irq1, g_irq12;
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
	outb(0x21,0xFE);outb(0xA1,0xEF);          /* unmask irq1 (master) and irq12 (slave bit4) */
}
static void wctr(uint8_t v){puts_("CTR");pph_(v);wcmd(0x60);wpar(v);putc_('\n');}

void probe_main(void){
	com1_init();
	cli();
	puts_("I8042-PROBE2 BEGIN\n");
	puts_("status0");pph_(inb(0x64));putc_('\n');
	cmd("RCTR1",0x20,1);
	cmd("SELFTEST",0xAA,1);
	cmd("AUXTEST-AB",0xAB,1);
	flush("s1");
	cmdp("AUXLOOP-5a",0x9F,0x5A,1);
	cmd("AUXTEST-A9",0xA9,1);
	cmd("A8",0xA8,1);
	cmd("AUXEN-A8",0xA8,0);
	cmd("RCTRb",0x20,1);
		/* NULL-FE dropped */
	wctr(0x61);
	cmd("RCTRc",0x20,1);
	flush("s2");
	dev1("reset(disabled)",0xFF,3);
	wctr(0x43);
	cmd("RCTRd",0x20,1);
	flush("s3");
	dev1("reset",0xFF,3);
	dev1("getid",0xF2,2);
	dev1("f3-200",0xF3,1); dev1("v200",200,1);
	dev1("f3-100",0xF3,1); dev1("v100",100,1);
	dev1("f3-80",0xF3,1);  dev1("v80",80,1);
	dev1("getid-imp",0xF2,2);
	dev1("f3-200b",0xF3,1); dev1("v200b",200,1);
	dev1("f3-100b",0xF3,1); dev1("v100b",100,1);
	dev1("f3-200c",0xF3,1); dev1("v200c",200,1);
	dev1("f3-80b",0xF3,1);  dev1("v80b",80,1);
	dev1("getid-imx",0xF2,2);
	cmdp("AUXLOOP-f0b",0x9F,0xF0,1);
	flush("s4");
	/* IRQ stage */
	idt_set(0x21,(void*)stub_irq1);
	idt_set(0x2C,(void*)stub_irq12);
	struct idtr r={sizeof(idt)-1,(uint32_t)idt};
	__asm__ volatile("lidt %0"::"m"(r));
	pic_init();
	sti();
	dev1("getid-irq",0xF2,0);
	for(uint64_t i=0;i<30000000ULL;i++){if(g_irq12>=1)break;}
	puts_("IRQ12-after-getid=");phex((uint8_t)(g_irq12>15?15:g_irq12));putc_('\n');
	flush("drain-aux");
	kbd1("getid-irq",0xF2,0);
	for(uint64_t i=0;i<30000000ULL;i++){if(g_irq1>=1)break;}
	puts_("IRQ1-after-getid=");phex((uint8_t)(g_irq1>15?15:g_irq1));putc_('\n');
	flush("drain-kbd");
	cmdp("AUXLOOP-irq",0x9F,0xF0,0);
	for(uint64_t i=0;i<30000000ULL;i++){if(g_irq12>=2)break;}
	puts_("IRQ12-after-loop=");phex((uint8_t)(g_irq12>15?15:g_irq12));putc_('\n');
	flush("s5");
	cli();
	puts_("statusF");pph_(inb(0x64));putc_('\n');
	cmd("RCTRF",0x20,1);
	puts_("I8042-PROBE2 END\n");
	outb(0x501,0x31);
	for(;;);
}
