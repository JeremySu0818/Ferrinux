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
	outb(0x21,0xF9);outb(0xA1,0xEF);   /* master: unmask IRQ1 + IRQ2(cascade); slave: unmask IRQ12 */
}
static void wctr(uint8_t v){puts_("CTR");pph_(v);wcmd(0x60);wpar(v);putc_('\n');}

/* wait for ring12 to reach n bytes; returns 0 on timeout */
static int auxwait(uint32_t n){
	for(uint32_t i=0;i<30000000u;i++){if(g_ring12_idx>=n)return 1;}
	return 0;
}
static int kbdwait(uint32_t n){
	for(uint32_t i=0;i<30000000u;i++){if(g_ring1_idx>=n)return 1;}
	return 0;
}
/* kernel route: each byte via 0xD4 (I8042_CMD_AUX_SEND) */
static void a4(const char*tag,uint8_t b){puts_("A4 ");puts_(tag);pph_(b);wcmd(0xD4);wpar(b);putc_('\n');}
static void r12(uint32_t from,uint32_t to){puts_(" ring12:");for(uint32_t i=from;i<to;i++){pph_(g_ring12[i]);}putc_('\n');}

void probe_main(void){
	com1_init();
	cli();
	puts_("I8042-PROBE7 BEGIN\n");
	flush("initial");
	/* --- i8042_controller_init: RCTR stable x2, WCTR(ctr|KBDDIS & ~KBDINT) --- */
	cmd("RCTR1",0x20,1);
	cmd("RCTR2",0x20,1);
	wctr(0x70);
	/* --- check_aux --- */
	flush("aux1");
	/* LOOP: I8042_CMD_AUX_LOOP & 0xf0ff = 0xd3 route-write */
	puts_("CMDP AUXLOOP-D3 5A\n");wcmd(0xD3);wpar(0x5A);rdlog(1);putc_('\n');
	cmd("AUXDIS-A7",0xA7,0);cmd("RCTR-a7",0x20,1);
	cmd("AUXEN-A8",0xA8,0);cmd("RCTR-a8",0x20,1);
	/* enable_aux_port: ctr(0x50) &=~AUXDIS |AUXINT -> 0x52 */
	wctr(0x52);
	cmd("RCTR-e",0x20,1);
	/* arm IRQ12 with cascade unmasked */
	idt_set(0x21,(void*)stub_irq1);
	idt_set(0x2C,(void*)stub_irq12);
	struct idtr r={sizeof(idt)-1,(uint32_t)idt};
	__asm__ volatile("lidt %0"::"m"(r));
	pic_init();
	sti();
	puts_("CMDP LOOP-D3-a5\n");wcmd(0xD3);wpar(0xA5);
	int got=0;
	for(uint32_t i=0;i<30000000u;i++){if(g_ring12_idx>=1){got=1;break;}}
	cli();
	puts_("IRQ12cnt=");phex((uint8_t)(g_ring12_idx>255?255:g_ring12_idx));
	puts_(" ring12[0..3]:");for(uint32_t i=0;i<4;i++){pph_(g_ring12[i]);}
	puts_(" st");phex(inb(0x64));putc_('\n');
	if(!got){puts_(" aux-IRQ NOT delivered; polling:");rdlog(1);putc_('\n');}
	/* check_aux out: ctr |= AUXDIS; &= ~AUXINT -> 0x70 */
	wctr(0x70);
	/* --- i8042_check_mux -> set_mux_mode legs (at AUXDIS set) --- */
	flush("mux0");
	puts_("CMDP MUX-D3-f0\n");wcmd(0xD3);wpar(0xF0);rdlog(1);putc_('\n');
	puts_("CMDP MUX-D3-f6\n");wcmd(0xD3);wpar(0xF6);rdlog(1);putc_('\n');
	puts_("CMDP MUX-D3-a5(expect != a5)\n");wcmd(0xD3);wpar(0xA5);rdlog(1);putc_('\n');
	/* setup_aux tail: aux_enable: 0x70 &~AUXDIS |AUXINT -> 0x52 */
	wctr(0x52);
	/* setup_kbd: enable_kbd: 0x52 &~KBDDIS |KBDINT -> 0x43 */
	wctr(0x43);
	cmd("RCTR-f",0x20,1);
	sti();
	/* atkbd stage: GETID via raw 0x60 */
	uint32_t k0=g_ring1_idx;
	puts_("KBD f2 (GETID)\n");wpar(0xF2);
	if(!kbdwait(k0+3))puts_(" kbdwait TIMEOUT");
	r12(0,0);puts_(" ring1:");for(uint32_t i=k0;i<k0+3;i++){pph_(g_ring1[i]);}putc_('\n');
	/* --- psmouse stage at ctr 0x61: every byte via 0xD4 --- */
	uint32_t idx;
	idx=g_ring12_idx; a4("getid",0xF2); auxwait(idx+2); r12(idx,g_ring12_idx);
	idx=g_ring12_idx; a4("reset",0xFF);  auxwait(idx+3); r12(idx,g_ring12_idx);
	idx=g_ring12_idx; a4("disable",0xF5);auxwait(idx+1); r12(idx,g_ring12_idx);
	/* IMPS magic: rate 200,100,80 */
	idx=g_ring12_idx; a4("f3",0xF3); a4("c8",0xC8); auxwait(idx+2); r12(idx,g_ring12_idx);
	idx=g_ring12_idx; a4("f3",0xF3); a4("64",0x64); auxwait(idx+2); r12(idx,g_ring12_idx);
	idx=g_ring12_idx; a4("f3",0xF3); a4("50",0x50); auxwait(idx+2); r12(idx,g_ring12_idx);
	idx=g_ring12_idx; a4("getid-imp",0xF2); auxwait(idx+2); r12(idx,g_ring12_idx);
	/* IMEX magic: rate 200,100,200,80 */
	idx=g_ring12_idx; a4("f3",0xF3); a4("c8",0xC8);
	idx=g_ring12_idx; a4("f3",0xF3); a4("64",0x64);
	idx=g_ring12_idx; a4("f3",0xF3); a4("c8",0xC8);
	idx=g_ring12_idx; a4("f3",0xF3); a4("50",0x50); auxwait(idx+8); r12(idx,g_ring12_idx);
	idx=g_ring12_idx; a4("getid-imex",0xF2); auxwait(idx+2); r12(idx,g_ring12_idx);
	idx=g_ring12_idx; a4("status-e9",0xE9); auxwait(idx+4); r12(idx,g_ring12_idx);
	idx=g_ring12_idx; a4("defaults-f6",0xF6); auxwait(idx+1); r12(idx,g_ring12_idx);
	idx=g_ring12_idx; a4("enable-f4",0xF4); auxwait(idx+1); r12(idx,g_ring12_idx);
	cli();
	puts_("final IRQ1=");phex((uint8_t)(g_ring1_idx>255?255:g_ring1_idx));
	puts_(" auxbytes=");phex((uint8_t)(g_ring12_idx>255?255:g_ring12_idx));putc_('\n');
	cmd("RCTR-z",0x20,1);
	puts_("I8042-PROBE7 END\n");
	outb(0x501,0x31);
	for(;;);
}
