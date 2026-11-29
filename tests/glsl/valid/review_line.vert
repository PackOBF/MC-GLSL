#version 450
#define OBSERVE(x) __LINE__
#line 70 1
void main(){int x=__LINE__;gl_Position=vec4(x,__LINE__,__FILE__,OBSERVE(
    0
));}
