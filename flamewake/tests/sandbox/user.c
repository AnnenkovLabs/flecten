// The pretend user of the sandbox. 0x01 "x y button\n": mouse, in thousandths of the screen. 0x02 "evdev-code 0|1\n": one key. Else: types it.
#define _GNU_SOURCE
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <sys/mman.h>
#include <time.h>
#include <wayland-client.h>
#include <xkbcommon/xkbcommon.h>
#include "virtual-keyboard-unstable-v1.h"
#include "wlr-virtual-pointer-unstable-v1.h"
static struct zwlr_virtual_pointer_manager_v1*pm;
static struct wl_seat*seat; static struct zwp_virtual_keyboard_manager_v1*m;
static void g(void*d,struct wl_registry*r,uint32_t n,const char*i,uint32_t v){if(!strcmp(i,"zwlr_virtual_pointer_manager_v1"))pm=wl_registry_bind(r,n,&zwlr_virtual_pointer_manager_v1_interface,1); if(!strcmp(i,"wl_seat")&&!seat)seat=wl_registry_bind(r,n,&wl_seat_interface,1); if(!strcmp(i,"zwp_virtual_keyboard_manager_v1"))m=wl_registry_bind(r,n,&zwp_virtual_keyboard_manager_v1_interface,1);}
static void gr(void*d,struct wl_registry*r,uint32_t n){}
static uint32_t ms(){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec*1000+t.tv_nsec/1000000;}
int main(){ struct wl_display*d=wl_display_connect(0); struct wl_registry_listener l={g,gr}; wl_registry_add_listener(wl_display_get_registry(d),&l,0); wl_display_roundtrip(d);
 struct xkb_rule_names n={"evdev","pc105","us,ru,ua","",""}; struct xkb_context*c=xkb_context_new(0); char*s=xkb_keymap_get_as_string(xkb_keymap_new_from_names(c,&n,0),XKB_KEYMAP_FORMAT_TEXT_V1);
 int fd=memfd_create("k",0); write(fd,s,strlen(s)+1); struct zwp_virtual_keyboard_v1*k=zwp_virtual_keyboard_manager_v1_create_virtual_keyboard(m,seat);
 zwp_virtual_keyboard_v1_keymap(k,1,fd,strlen(s)+1); zwp_virtual_keyboard_v1_modifiers(k,0,0,0,0); wl_display_roundtrip(d);
struct zwlr_virtual_pointer_v1*vp=zwlr_virtual_pointer_manager_v1_create_virtual_pointer(pm,seat);wl_display_roundtrip(d);
 const char*rows[]={"qwertyuiop","asdfghjkl","zxcvbnm"}; int base[]={16,30,44}, ch;
 while((ch=getchar())!=EOF){  if(ch==2){int c,s;scanf("%d %d",&c,&s);getchar();zwp_virtual_keyboard_v1_key(k,ms(),c,s);wl_display_roundtrip(d);continue;} if(ch==1){int x,y,b;scanf("%d %d %d",&x,&y,&b);getchar(); for(int k=0;k<3;k++){zwlr_virtual_pointer_v1_motion_absolute(vp,ms(),x+k,y,1000,1000);zwlr_virtual_pointer_v1_frame(vp);wl_display_roundtrip(d);usleep(20000);} if(b){zwlr_virtual_pointer_v1_button(vp,ms(),b,1);zwlr_virtual_pointer_v1_frame(vp);wl_display_roundtrip(d);usleep(40000);zwlr_virtual_pointer_v1_button(vp,ms(),b,0);zwlr_virtual_pointer_v1_frame(vp);wl_display_roundtrip(d);} continue;} int code=ch==' '?57:ch=='\n'?28:0,ctl=ch==4; if(ctl)code=32; for(int r=0;r<3&&!code;r++){const char*p=strchr(rows[r],ch); if(p)code=base[r]+(p-rows[r]);}
  if(ctl)zwp_virtual_keyboard_v1_modifiers(k,4,0,0,0);
  zwp_virtual_keyboard_v1_key(k,ms(),code,1); wl_display_flush(d); usleep(8000); zwp_virtual_keyboard_v1_key(k,ms(),code,0); if(ctl)zwp_virtual_keyboard_v1_modifiers(k,0,0,0,0); wl_display_roundtrip(d); usleep(17000);} pause(); }
