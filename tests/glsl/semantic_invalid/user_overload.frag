#version 150
// expect-validation: no-matching-overload
void f(float a){}
void f(vec3 a){}
void main(){ f(vec2(1)); }
