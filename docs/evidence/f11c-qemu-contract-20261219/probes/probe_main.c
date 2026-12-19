#include <stdint.h>

static inline void outb(uint16_t p, uint8_t v){__asm__ volatile("outb %0,%1"::"a"(v),"Nd"(p));}
static inline uint8_t inb(uint16_t p){uint8_t v;__asm__ volatile("inb %1,%0":"=a"(v):"Nd"(p));return v;}
static inline void iodelay(void){outb(0x80,0);}

static void com1_init(void){outb(0x3f9,0);outb(0x3fb,0x80);outb(0x3f8,12);outb(0x3f9,0);outb(0x3fb,0x03);outb(0x3fa,0xC7);outb(0x3fc,0x0B);}
static void putc_(char c){while(!(inb(0x3fd)&0x20));outb(0x3f8,c);}
static void puts_(const char*s){while(*s)putc_(*s++);}
static void phex(uint8_t v){const char*h="0123456789ABCDEF";putc_(h[v>>4]);putc_(h[v&0xf]);}
static void pph_(uint8_t v){puts_(" ");phex(v);}

static int ibf_free(void){for(int i=0;i<4000000;i++){if(!(inb(0x64)&2))return 1;iodelay();}return 0;}
static int obf_wait(void){for(int i=0;i<4000000;i++){if(inb(0x64)&1)return 1;iodelay();}return 0;}
static void wcmd(uint8_t c){ibf_free();outb(0x64,c);}
static void wpar(uint8_t c){ibf_free();outb(0x60,c);}

static void rdlog(uint8_t n){
	for(uint8_t i=0;i<n;i++){
		if(!obf_wait()){puts_(" TIMEOUT");return;}
		uint8_t s=inb(0x64), d=inb(0x60);
		pph_(d);puts_("/st");phex(s);
	}
}

/* controller command, optional controller-data responses */
static void cmd(const char*tag,uint8_t c,uint8_t rn){puts_("CMD ");puts_(tag);pph_(c);wcmd(c);if(rn)rdlog(rn);putc_('\n');}
/* controller command + one parameter + responses */
static void cmdp(const char*tag,uint8_t c,uint8_t p,uint8_t rn){puts_("CMDP ");puts_(tag);pph_(c);wcmd(c);pph_(p);wpar(p);if(rn)rdlog(rn);putc_('\n');}
/* device command routed via 0xD3 (aux) or 0xED (kbd) */
static void dev1(const char*tag,uint8_t route,uint8_t b,uint8_t rn){puts_("DEV ");puts_(tag);wcmd(route);pph_(b);wpar(b);if(rn)rdlog(rn);putc_('\n');}
/* keyboard bytes: raw data-register writes (serio -> i8042_write_data) */
static void kbd1(const char*tag,uint8_t b,uint8_t rn){puts_("KBD ");puts_(tag);pph_(b);wpar(b);if(rn)rdlog(rn);putc_('\n');}
static void kbd2(const char*tag,uint8_t b,uint8_t p,uint8_t rn){puts_("KBD2 ");puts_(tag);pph_(b);wpar(b);pph_(p);wpar(p);if(rn)rdlog(rn);putc_('\n');}
/* mouse param byte: separately routed (ps2 engine does one routed write per byte) */
static void aux1(const char*tag,uint8_t b,uint8_t rn){puts_("AUX1 ");puts_(tag);pph_(b);wcmd(0xD3);wpar(b);if(rn)rdlog(rn);putc_('\n');}
/* raw byte straight to 0x60 (follows a device command with pending param) */
static void raw1(uint8_t b){pph_(b);wpar(b);}

static void flush(const char*tag){
	puts_("FLUSH ");puts_(tag);
	for(int i=0;i<16;i++){if(!(inb(0x64)&1))break;uint8_t s=inb(0x64);uint8_t d=inb(0x60);puts_(" drain");pph_(d);puts_("/st");phex(s);iodelay();}
	putc_('\n');
}

void probe_main(void){
	com1_init();
	puts_("I8042-PROBE BEGIN\n");
	puts_("status0");pph_(inb(0x64));putc_('\n');

	cmd("RCTR1",0x20,1);
	cmd("RCTR2",0x20,1);
	cmd("SELFTEST",0xAA,1);
	flush("post-selftest");
	cmd("RCTR3",0x20,1);
	cmdp("LOOP-f0",0x9F,0xF0,1);
	cmdp("LOOP-f6",0x9F,0xF6,1);
	cmdp("LOOP-a5",0x9F,0xA5,1);
	cmd("MUXEN",0xA7,0);
	flush("post-mux");
	cmdp("ECHO",0xEE,0x12,1);
	cmd("RCTR4",0x20,1);
	puts_("CTR000");wcmd(0x60);wpar(0x00);putc_('\n');

	dev1("AUX-reset",0xD3,0xFF,3);
	dev1("AUX-enable",0xD3,0xF4,1);
	dev1("AUX-getid",0xD3,0xF2,2);
	/* IMPS magic: rates 200,100,80 */
	dev1("AUX-f3a",0xD3,0xF3,1); aux1("AUX-v200",200,1);
	dev1("AUX-f3b",0xD3,0xF3,1); aux1("AUX-v100",100,1);
	dev1("AUX-f3c",0xD3,0xF3,1); aux1("AUX-v80",80,1);
	dev1("AUX-getid-imp",0xD3,0xF2,2);
	/* IMEX magic: rates 200,100,200,80 */
	dev1("AUX-f3d",0xD3,0xF3,1); aux1("AUX-v200b",200,1);
	dev1("AUX-f3e",0xD3,0xF3,1); aux1("AUX-v100b",100,1);
	dev1("AUX-f3f",0xD3,0xF3,1); aux1("AUX-v200c",200,1);
	dev1("AUX-f3g",0xD3,0xF3,1); aux1("AUX-v80b",80,1);
	dev1("AUX-getid-imx",0xD3,0xF2,2);
	dev1("AUX-poll",0xD3,0xEB,4);
	dev1("AUX-gssr",0xD3,0xE9,4);
	dev1("AUX-restdis",0xD3,0xF5,1);

	cmd("KBDDIS",0xAD,0);
	cmd("KBDEN",0xAE,0);
	kbd1("getid",0xF2,3);
	kbd2("leds0",0xED,0x00,2);
	kbd1("enable",0xF4,1);
	kbd2("gscan0",0xF0,0x00,2);
	kbd1("reset",0xFF,3);

	cmd("A20RD",0xD0,1);
	puts_("CTR001");wcmd(0x60);wpar(0x01);putc_('\n'); /* XLATE on, ports disabled */
	cmd("A20RD2",0xD0,1);
	puts_("port92");phex(inb(0x92));putc_('\n');
	puts_("statusF");pph_(inb(0x64));putc_('\n');
	cmd("RCTRF",0x20,1);
	flush("final");
	puts_("I8042-PROBE END\n");
	outb(0x501,0x31);
	for(;;);
}
