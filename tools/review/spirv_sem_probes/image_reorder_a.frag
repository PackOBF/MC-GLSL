#version 430
layout(r32f,binding=0) uniform image2D img;
layout(location=0) out vec4 o;
void main(){ vec4 t=imageLoad(img,ivec2(0)); imageStore(img,ivec2(0),vec4(2.)); o=t; }
