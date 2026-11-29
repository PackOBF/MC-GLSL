#version 430
layout(r32f,binding=0) uniform image2D img;
layout(location=0) out vec4 o;
void main(){ imageStore(img,ivec2(0),vec4(2.)); vec4 t=imageLoad(img,ivec2(0)); o=t; }
