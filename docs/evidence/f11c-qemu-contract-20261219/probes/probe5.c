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
static void rdlog(uint8_t n){
	for(uint8_t i=0;i<n;i++){
		if(!obf_wait()){puts_(" TIMEOUT");return;}
		uint8_t s=inb(0x64), d=inb(0x60);
		pph_(d);puts_("/st");phex(s);
	}
}
static void cmd(const char*tag,uint8_t c,uint8_t rn){puts_("CMD ");puts_(tag);pph_(c);wcmd(c);if(rn)rdlog(rn);putc_('\n');}
static void cmdp(const char*tag,uint8_t c,uint8_t p,uint8_t rn){puts_("CMDP ");puts_(tag);pph_(c);wcmd(c);pph_(p);wpar(p);if(rn)rdlog(rn);putc_('\n');}
/* aux write via 0xD4 (I8042_CMD_AUX_SEND) — the kernel's route */
static void aux4(const char*tag,uint8_t b,uint8_t rn){puts_("A4 ");puts_(tag);pph_(b);wcmd(0xD4);wpar(b);if(rn)rdlog(rn);putc_('\n');}
static void aux3(const char*tag,uint8_t b,uint8_t rn){puts_("A3 ");puts_(tag);pph_(b);wcmd(0xD3);wpar(b);if(rn)rdlog(rn);putc_('\n');}
static void kbd1(const char*tag,uint8_t b,uint8_t rn){puts_("KBD ");puts_(tag);pph_(b);wpar(b);if(rn)rdlog(rn);putc_('\n');}
static void flush(const char*tag){
	puts_("FLUSH ");puts_(tag);
	for(int i=0;i<16;i++){if(!(inb(0x64)&1))break;uint8_t s=inb(0x64);uint8_t d=inb(0x60);puts_(" drain");pph_(d);puts_("/st");phex(s);iodelay();}
	putc_('\n');
}

	extern volatile uint32_t g_irq1, g_irq12;
extern volatile uint8_t g_ring1[256], g_ring12[256];
extern volatile uint32_t g_ring1_idx, g_ring12_idx;struct idte{uint16_t lo,sel;uint8_t zero,type;uint16_t hi;}__attribute__((packed));
static struct idte idt[256] __attribute__((aligned(16)));
struct idtr{uint16_t lim;uint32_t base;}__attribute__((packed));
extern void stub_irq1(void);
extern void stub_irq12(void);
static void idt_set(int n,void*h){idt[n].lo=(uint32_t)h&0xffff;idt[n].sel=0x08;idt[n].zero=0;idt[n].type=0x8E;idt[n].hi=(uint32_t)h>>16;}
static void pic_init(void){
	outb(0x21,0xFF);outb(0xA1,0xFF);
	outb(0x20,0x11);iodelay();outb(0x21,0x20);iodelay();outb(0x21,0x04);iodelay();outb(0x21,0x01);iodelay();
	outb(0xA0,0x11);iodelay();outb(0xA1,0x28);iodelay();outb(0xA1,0x02);iodelay();outb(0xA1,0x01);iodelay();
	outb(0x21,0xFD);outb(0xA1,0xEF);
}
static void wctr(uint8_t v){puts_("CTR");pph_(v);wcmd(0x60);wpar(v);putc_('\n');}

void probe_main(void){
	com1_init();
	cli();
	puts_("I8042-PROBE3 BEGIN\n");
	/* controller_check: flush */
	flush("initial");
	/* i8042_platform_init A20: 0xd1 param 0xdf; null 0xff */
	cmdp("A20-D1",0xD1,0xDF,0);
	cmd("NULL",0xFF,1);
	flush("post-null");
	/* controller_init: RCTR x2 stable, keylock status, WCTR(ctr|KBDDIS &~KBDINT) */
	cmd("RCTR1",0x20,1);
	cmd("RCTR2",0x20,1);
	puts_("KEYLOCKCHK status");pph_(inb(0x64));putc_('\n');
	wctr(0x71);            /* 0x61 | KBDDIS(0x10), KBDINT stays 1? kernel: |=KBDDIS, &=~KBDINT -> 0x70|0x01? do exact: 0x61|0x10=0x71; ~0x01 -> 0x70 */
	wctr(0x70);
	flush("post-kbdis");
	/* setup_aux check_aux exact: */
	flush("aux1");
	cmdp("AUXLOOP-D3-5a",0xD3,0x5A,1);   /* expect 5a echo? */
	cmd("AUXTEST-A9",0xA9,1);
	cmd("AUXDIS-A7",0xA7,0); cmd("RCTR-a7",0x20,1);
	cmd("AUXEN-A8",0xA8,0);  cmd("RCTR-a8",0x20,1);
	/* enable aux PORT + both ints + xlate: 0x43 (AUXDIS cleared, AUXINT, KBDINT, XLATE) */
	wctr(0x43);
	cmd("RCTR-i",0x20,1);
	puts_("HB1\n");
	/* arm IRQ */
	idt_set(0x21,(void*)stub_irq1);
	idt_set(0x2C,(void*)stub_irq12);
	struct idtr r={sizeof(idt)-1,(uint32_t)idt};
	__asm__ volatile("lidt %0"::"m"(r));
	pic_init();
	puts_("HB2\n");
	sti();
	puts_("HB3\n");
	cmdp("LOOP-D3-a5",0xD3,0xA5,0);
	puts_("HB4\n");
	puts_("HB5\n");
	for(uint32_t i=0;i<2000000u;i++){if(g_irq12>=1)break;}
	puts_("IRQ12cnt=");phex((uint8_t)(g_irq12>255?255:g_irq12));
	puts_(" ring12idx=");phex((uint8_t)g_ring12_idx);
	for(uint32_t i=0;i<g_ring12_idx&&i<4;i++){pph_(g_ring12[i]);}
	/* PIC state: slave IRR/ISR/IMR */
	outb(0xA0,0x0A);puts_(" sIRR=");phex(inb(0xA1));
	outb(0xA0,0x0B);puts_(" sISR=");phex(inb(0xA1));
	outb(0xA1,0x0E);puts_(" sIMR=");phex(inb(0xA1));
	outb(0x20,0x0A);puts_(" mIRR=");phex(inb(0x21));
	outb(0x20,0x0B);puts_(" mISR=");phex(inb(0x21));
	puts_(" st");phex(inb(0x64));putc_('\n');
	if(obf_wait()){uint8_t s=inb(0x64),d=inb(0x60);puts_(" polled data");phex(d);puts_("/st");phex(s);putc_('\n');}

	/* kernel ctr after enable_kbd (ctr=0x43 |KBDINT, ~KBDDIS, ~AUXDIS) = 0x43; kbd leg keeps aux int on */
	wctr(0x43);
	cmd("RCTR-k",0x20,1);
	flush("kbd1");
	kbd1("f2",0xF2,0);
	for(uint64_t i=0;i<50000000ULL;i++){if(g_irq1>=3)break;}
	puts_("IRQ1-after-f2=");phex((uint8_t)(g_irq1>255?255:g_irq1));
	puts_(" ring1:");
	for(uint32_t i=0;i<g_ring1_idx&&i<8;i++){pph_(g_ring1[i]);}
	rdlog(3);putc_('\n');
	/* mouse dance via D4 */
	/* real mouse dance via 0xD4 (kernel I8042_CMD_AUX_SEND) */
	flush("auxd");
	puts_("ring12tail from=");phex((uint8_t)g_ring12_idx);putc_('\n');
	aux4("reset-FF",0xFF,0);
	for(uint32_t i=0;i<20000000u;i++){if(g_ring12_idx>=3)break;}
	puts_("reset ring:");for(uint32_t i=0;i<6;i++){pph_(g_ring12[i]);}putc_('\n');
	aux4("getid-F2",0xF2,0);
	for(uint32_t i=0;i<20000000u;i++){if(g_ring12_idx>=9)break;}
	puts_("after-getid ring:");for(uint32_t i=6;i<12;i++){pph_(g_ring12[i]);}putc_('\n');
	/* IMPS magic 200,100,80 then getid */
	aux4("f3a",0xF3,0);aux4("v200",200,0);
	aux4("f3b",0xF3,0);aux4("v100",100,0);
	aux4("f3c",0xF3,0);aux4("v80",80,0);
	flush("pre-imps-id");
	aux4("getid2",0xF2,0);
	for(uint32_t i=0;i<20000000u;i++){if(g_ring12_idx>=13)break;}
	puts_("imps-id ring:");for(uint32_t i=0;i<14;i++){pph_(g_ring12[i]);}putc_('\n');
	puts_("final IRQ1=");phex((uint8_t)(g_irq1>255?255:g_irq1));puts_(" IRQ12=");phex((uint8_t)(g_irq12>255?255:g_irq12));putc_('\n');
	cli();
	puts_("I8042-PROBE3 END\n");
	outb(0x501,0x31);
	for(;;);
}
