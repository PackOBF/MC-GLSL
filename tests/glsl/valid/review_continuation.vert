#version 450
#if \
 __LINE__ == 3
#define RESULT 1
#else
#define RESULT 0
#endif
void main(){gl_Position=vec4(RESULT);}
