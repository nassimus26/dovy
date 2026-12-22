; Generated from math.c by generate.py, with Ubuntu clang version 18.1.3 (1ubuntu1). Do not edit.

@dovy_gpu_atan.atanhi = internal unnamed_addr constant [4 x double] [double 0x3FDDAC670561BB4F, double 0x3FE921FB54442D18, double 0x3FEF730BD281F69B, double 0x3FF921FB54442D18], align 8
@dovy_gpu_atan.atanlo = internal unnamed_addr constant [4 x double] [double 0x3C7A2B7F222F65E2, double 0x3C81A62633145C07, double 0x3C7007887AF0CBBD, double 0x3C91A62633145C07], align 8
@pp = internal unnamed_addr constant [5 x double] [double 0x3FC06EBA8214DB68, double 0xBFD4CD7D691CB913, double 0xBF9D2A51DBD7194F, double 0xBF77A291236668E4, double 0xBEF8EAD6120016AC], align 8
@qq = internal unnamed_addr constant [6 x double] [double 1.000000e+00, double 0x3FD97779CDDADC09, double 0x3FB0A54C5536CEBA, double 0x3F74D022C4D36B0F, double 0x3F215DC9221C1A10, double 0xBED09C4342A26120], align 8
@pa = internal unnamed_addr constant [7 x double] [double 0xBF6359B8BEF77538, double 0x3FDA8D00AD92B34D, double 0xBFD7D240FBB8C3F1, double 0x3FD45FCA805120E4, double 0xBFBC63983D3E28EC, double 0x3FA22A36599795EB, double 0xBF61BF380A96073F], align 8
@qa = internal unnamed_addr constant [7 x double] [double 1.000000e+00, double 0x3FBB3E6618EEE323, double 0x3FE14AF092EB6F33, double 0x3FB2635CD99FE9A7, double 0x3FC02660E763351F, double 0x3F8BEDC26B51DD1C, double 0x3F888B545735151D], align 8
@ra = internal unnamed_addr constant [8 x double] [double 0xBF843412600D6435, double 0xBFE63416E4BA7360, double 0xC0251E0441B0E726, double 0xC04F300AE4CBA38D, double 0xC0644CB184282266, double 0xC067135CEBCCABB2, double 0xC054526557E4D2F2, double 0xC023A0EFC69AC25C], align 8
@sa = internal unnamed_addr constant [9 x double] [double 1.000000e+00, double 0x4033A6B9BD707687, double 0x4061350C526AE721, double 0x407B290DD58A1A71, double 0x40842B1921EC2868, double 0x407AD02157700314, double 0x405B28A3EE48AE2C, double 0x401A47EF8E484A93, double 0xBFAEEFF2EE749A62], align 8
@rb = internal unnamed_addr constant [7 x double] [double 0xBF84341239E86F4A, double 0xBFE993BA70C285DE, double 0xC031C209555F995A, double 0xC064145D43C5ED98, double 0xC083EC881375F228, double 0xC09004616A2E5992, double 0xC07E384E9BDC383F], align 8
@sb = internal unnamed_addr constant [8 x double] [double 1.000000e+00, double 0x403E568B261D5190, double 0x40745CAE221B9F0A, double 0x409802EB189D5118, double 0x40A8FFB7688C246A, double 0x40A3F219CEDF3BE6, double 0x407DA874E79FE763, double 0xC03670E242712D62], align 8

define internal noundef double @dovy_gpu_fabs(double noundef %0) {
  %2 = tail call double @llvm.fabs.f64(double %0)
  ret double %2
}

define internal double @dovy_gpu_trunc(double noundef %0) {
  %2 = tail call noundef double @llvm.fabs.f64(double %0)
  %3 = fcmp olt double %2, 0x4330000000000000
  br i1 %3, label %4, label %13

4:                                                ; preds = %1
  %5 = fptosi double %0 to i64
  %6 = sitofp i64 %5 to double
  %7 = tail call double @llvm.fabs.f64(double %6)
  %8 = bitcast double %7 to i64
  %9 = bitcast double %0 to i64
  %10 = and i64 %9, -9223372036854775808
  %11 = or disjoint i64 %10, %8
  %12 = bitcast i64 %11 to double
  br label %13

13:                                               ; preds = %1, %4
  %14 = phi double [ %12, %4 ], [ %0, %1 ]
  ret double %14
}

define internal double @dovy_gpu_floor(double noundef %0) {
  %2 = tail call noundef double @llvm.fabs.f64(double %0)
  %3 = fcmp olt double %2, 0x4330000000000000
  br i1 %3, label %4, label %13

4:                                                ; preds = %1
  %5 = fptosi double %0 to i64
  %6 = sitofp i64 %5 to double
  %7 = tail call double @llvm.fabs.f64(double %6)
  %8 = bitcast double %7 to i64
  %9 = bitcast double %0 to i64
  %10 = and i64 %9, -9223372036854775808
  %11 = or disjoint i64 %10, %8
  %12 = bitcast i64 %11 to double
  br label %13

13:                                               ; preds = %1, %4
  %14 = phi double [ %12, %4 ], [ %0, %1 ]
  %15 = fcmp ogt double %14, %0
  %16 = fadd double %14, -1.000000e+00
  %17 = select i1 %15, double %16, double %14
  ret double %17
}

define internal double @dovy_gpu_ceil(double noundef %0) {
  %2 = tail call noundef double @llvm.fabs.f64(double %0)
  %3 = fcmp olt double %2, 0x4330000000000000
  br i1 %3, label %4, label %13

4:                                                ; preds = %1
  %5 = fptosi double %0 to i64
  %6 = sitofp i64 %5 to double
  %7 = tail call double @llvm.fabs.f64(double %6)
  %8 = bitcast double %7 to i64
  %9 = bitcast double %0 to i64
  %10 = and i64 %9, -9223372036854775808
  %11 = or disjoint i64 %10, %8
  %12 = bitcast i64 %11 to double
  br label %13

13:                                               ; preds = %1, %4
  %14 = phi double [ %12, %4 ], [ %0, %1 ]
  %15 = fcmp olt double %14, %0
  %16 = fadd double %14, 1.000000e+00
  %17 = select i1 %15, double %16, double %14
  ret double %17
}

define internal double @dovy_gpu_round(double noundef %0) {
  %2 = tail call noundef double @llvm.fabs.f64(double %0)
  %3 = fcmp olt double %2, 0x4330000000000000
  br i1 %3, label %4, label %24

4:                                                ; preds = %1
  %5 = fptosi double %0 to i64
  %6 = sitofp i64 %5 to double
  %7 = tail call double @llvm.fabs.f64(double %6)
  %8 = bitcast double %7 to i64
  %9 = bitcast double %0 to i64
  %10 = and i64 %9, -9223372036854775808
  %11 = or disjoint i64 %10, %8
  %12 = bitcast i64 %11 to double
  %13 = fsub double %0, %12
  %14 = tail call noundef double @llvm.fabs.f64(double %13)
  %15 = fcmp ult double %14, 5.000000e-01
  %16 = or disjoint i64 %10, 4607182418800017408
  %17 = bitcast i64 %16 to double
  %18 = select i1 %15, double -0.000000e+00, double %17
  %19 = fadd double %18, %12
  %20 = tail call double @llvm.fabs.f64(double %19)
  %21 = bitcast double %20 to i64
  %22 = or disjoint i64 %10, %21
  %23 = bitcast i64 %22 to double
  br label %24

24:                                               ; preds = %1, %4
  %25 = phi double [ %23, %4 ], [ %0, %1 ]
  ret double %25
}

define internal double @dovy_gpu_exp(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %67

3:                                                ; preds = %1
  %4 = fcmp ogt double %0, 0x40862E42FEFA39EF
  br i1 %4, label %67, label %5

5:                                                ; preds = %3
  %6 = fcmp olt double %0, 0xC0874910D52D3051
  br i1 %6, label %67, label %7

7:                                                ; preds = %5
  %8 = tail call noundef double @llvm.fabs.f64(double %0)
  %9 = fcmp olt double %8, 0x3C90000000000000
  br i1 %9, label %10, label %12

10:                                               ; preds = %7
  %11 = fadd double %0, 1.000000e+00
  br label %67

12:                                               ; preds = %7
  %13 = fmul double %0, 0x3FF71547652B82FE
  %14 = fadd double %13, 0x4338000000000000
  %15 = fadd double %14, 0xC338000000000000
  %16 = fptosi double %15 to i32
  %17 = fmul double %15, 0x3FE62E42FEE00000
  %18 = fsub double %0, %17
  %19 = fmul double %15, 0x3DEA39EF35793C76
  %20 = fsub double %18, %19
  %21 = fmul double %20, %20
  %22 = fmul double %21, 0x3E66376972BEA4D0
  %23 = fadd double %22, 0xBEBBBD41C5D26BF1
  %24 = fmul double %21, %23
  %25 = fadd double %24, 0x3F11566AAF25DE2C
  %26 = fmul double %21, %25
  %27 = fadd double %26, 0xBF66C16C16BEBD93
  %28 = fmul double %21, %27
  %29 = fadd double %28, 0x3FC555555555553E
  %30 = fmul double %21, %29
  %31 = fsub double %20, %30
  %32 = fmul double %20, %31
  %33 = fsub double 2.000000e+00, %31
  %34 = fdiv double %32, %33
  %35 = fsub double %19, %34
  %36 = fsub double %18, %35
  %37 = fadd double %36, 1.000000e+00
  %38 = icmp sgt i32 %16, 1023
  br i1 %38, label %39, label %48

39:                                               ; preds = %12
  %40 = fmul double %37, 0x7FE0000000000000
  %41 = add nsw i32 %16, -1023
  %42 = icmp ugt i32 %16, 2046
  %43 = fmul double %40, 0x7FE0000000000000
  %44 = tail call i32 @llvm.smin.i32(i32 %16, i32 3069)
  %45 = add nsw i32 %44, -2046
  %46 = select i1 %42, double %43, double %40
  %47 = select i1 %42, i32 %45, i32 %41
  br label %59

48:                                               ; preds = %12
  %49 = icmp slt i32 %16, -1022
  br i1 %49, label %50, label %59

50:                                               ; preds = %48
  %51 = fmul double %37, 0x360000000000000
  %52 = add nuw nsw i32 %16, 969
  %53 = icmp ult i32 %16, -1991
  %54 = fmul double %51, 0x360000000000000
  %55 = tail call i32 @llvm.smax.i32(i32 %16, i32 -2960)
  %56 = add nsw i32 %55, 1938
  %57 = select i1 %53, double %54, double %51
  %58 = select i1 %53, i32 %56, i32 %52
  br label %59

59:                                               ; preds = %39, %48, %50
  %60 = phi double [ %37, %48 ], [ %46, %39 ], [ %57, %50 ]
  %61 = phi i32 [ %16, %48 ], [ %47, %39 ], [ %58, %50 ]
  %62 = add nsw i32 %61, 1023
  %63 = zext nneg i32 %62 to i64
  %64 = shl nuw nsw i64 %63, 52
  %65 = bitcast i64 %64 to double
  %66 = fmul double %60, %65
  br label %67

67:                                               ; preds = %3, %5, %1, %59, %10
  %68 = phi double [ %11, %10 ], [ %66, %59 ], [ %0, %1 ], [ 0.000000e+00, %5 ], [ 0x7FF0000000000000, %3 ]
  ret double %68
}

define internal double @dovy_gpu_exp2(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %109

3:                                                ; preds = %1
  %4 = fcmp ult double %0, 1.024000e+03
  br i1 %4, label %5, label %109

5:                                                ; preds = %3
  %6 = fcmp olt double %0, -1.080000e+03
  br i1 %6, label %109, label %7

7:                                                ; preds = %5
  %8 = fadd double %0, 0x4338000000000000
  %9 = fadd double %8, 0xC338000000000000
  %10 = fsub double %0, %9
  %11 = fmul double %10, 0x3FE62E42FEFA39EF
  %12 = fcmp ord double %11, 0.000000e+00
  br i1 %12, label %13, label %77

13:                                               ; preds = %7
  %14 = fcmp ogt double %11, 0x40862E42FEFA39EF
  br i1 %14, label %77, label %15

15:                                               ; preds = %13
  %16 = fcmp olt double %11, 0xC0874910D52D3051
  br i1 %16, label %77, label %17

17:                                               ; preds = %15
  %18 = tail call noundef double @llvm.fabs.f64(double %11)
  %19 = fcmp olt double %18, 0x3C90000000000000
  br i1 %19, label %20, label %22

20:                                               ; preds = %17
  %21 = fadd double %11, 1.000000e+00
  br label %77

22:                                               ; preds = %17
  %23 = fmul double %11, 0x3FF71547652B82FE
  %24 = fadd double %23, 0x4338000000000000
  %25 = fadd double %24, 0xC338000000000000
  %26 = fptosi double %25 to i32
  %27 = fmul double %25, 0x3FE62E42FEE00000
  %28 = fsub double %11, %27
  %29 = fmul double %25, 0x3DEA39EF35793C76
  %30 = fsub double %28, %29
  %31 = fmul double %30, %30
  %32 = fmul double %31, 0x3E66376972BEA4D0
  %33 = fadd double %32, 0xBEBBBD41C5D26BF1
  %34 = fmul double %31, %33
  %35 = fadd double %34, 0x3F11566AAF25DE2C
  %36 = fmul double %31, %35
  %37 = fadd double %36, 0xBF66C16C16BEBD93
  %38 = fmul double %31, %37
  %39 = fadd double %38, 0x3FC555555555553E
  %40 = fmul double %31, %39
  %41 = fsub double %30, %40
  %42 = fmul double %30, %41
  %43 = fsub double 2.000000e+00, %41
  %44 = fdiv double %42, %43
  %45 = fsub double %29, %44
  %46 = fsub double %28, %45
  %47 = fadd double %46, 1.000000e+00
  %48 = icmp sgt i32 %26, 1023
  br i1 %48, label %49, label %58

49:                                               ; preds = %22
  %50 = fmul double %47, 0x7FE0000000000000
  %51 = add nsw i32 %26, -1023
  %52 = icmp ugt i32 %26, 2046
  %53 = fmul double %50, 0x7FE0000000000000
  %54 = tail call i32 @llvm.smin.i32(i32 %26, i32 3069)
  %55 = add nsw i32 %54, -2046
  %56 = select i1 %52, double %53, double %50
  %57 = select i1 %52, i32 %55, i32 %51
  br label %69

58:                                               ; preds = %22
  %59 = icmp slt i32 %26, -1022
  br i1 %59, label %60, label %69

60:                                               ; preds = %58
  %61 = fmul double %47, 0x360000000000000
  %62 = add nuw nsw i32 %26, 969
  %63 = icmp ult i32 %26, -1991
  %64 = fmul double %61, 0x360000000000000
  %65 = tail call i32 @llvm.smax.i32(i32 %26, i32 -2960)
  %66 = add nsw i32 %65, 1938
  %67 = select i1 %63, double %64, double %61
  %68 = select i1 %63, i32 %66, i32 %62
  br label %69

69:                                               ; preds = %60, %58, %49
  %70 = phi double [ %47, %58 ], [ %56, %49 ], [ %67, %60 ]
  %71 = phi i32 [ %26, %58 ], [ %57, %49 ], [ %68, %60 ]
  %72 = add nsw i32 %71, 1023
  %73 = zext nneg i32 %72 to i64
  %74 = shl nuw nsw i64 %73, 52
  %75 = bitcast i64 %74 to double
  %76 = fmul double %70, %75
  br label %77

77:                                               ; preds = %7, %13, %15, %20, %69
  %78 = phi double [ %21, %20 ], [ %76, %69 ], [ %11, %7 ], [ 0.000000e+00, %15 ], [ 0x7FF0000000000000, %13 ]
  %79 = fptosi double %9 to i32
  %80 = icmp sgt i32 %79, 1023
  br i1 %80, label %81, label %90

81:                                               ; preds = %77
  %82 = fmul double %78, 0x7FE0000000000000
  %83 = add nsw i32 %79, -1023
  %84 = icmp ugt i32 %79, 2046
  %85 = fmul double %82, 0x7FE0000000000000
  %86 = tail call i32 @llvm.smin.i32(i32 %79, i32 3069)
  %87 = add nsw i32 %86, -2046
  %88 = select i1 %84, double %85, double %82
  %89 = select i1 %84, i32 %87, i32 %83
  br label %101

90:                                               ; preds = %77
  %91 = icmp slt i32 %79, -1022
  br i1 %91, label %92, label %101

92:                                               ; preds = %90
  %93 = fmul double %78, 0x360000000000000
  %94 = add nuw nsw i32 %79, 969
  %95 = icmp ult i32 %79, -1991
  %96 = fmul double %93, 0x360000000000000
  %97 = tail call i32 @llvm.smax.i32(i32 %79, i32 -2960)
  %98 = add nsw i32 %97, 1938
  %99 = select i1 %95, double %96, double %93
  %100 = select i1 %95, i32 %98, i32 %94
  br label %101

101:                                              ; preds = %81, %90, %92
  %102 = phi double [ %78, %90 ], [ %88, %81 ], [ %99, %92 ]
  %103 = phi i32 [ %79, %90 ], [ %89, %81 ], [ %100, %92 ]
  %104 = add nsw i32 %103, 1023
  %105 = zext nneg i32 %104 to i64
  %106 = shl nuw nsw i64 %105, 52
  %107 = bitcast i64 %106 to double
  %108 = fmul double %102, %107
  br label %109

109:                                              ; preds = %3, %5, %1, %101
  %110 = phi double [ %108, %101 ], [ %0, %1 ], [ 0.000000e+00, %5 ], [ 0x7FF0000000000000, %3 ]
  ret double %110
}

define internal double @dovy_gpu_log(double noundef %0) {
  %2 = bitcast double %0 to i64
  %3 = lshr i64 %2, 32
  %4 = trunc i64 %3 to i32
  %5 = fcmp ord double %0, 0.000000e+00
  br i1 %5, label %6, label %115

6:                                                ; preds = %1
  %7 = fcmp oeq double %0, 0.000000e+00
  br i1 %7, label %115, label %8

8:                                                ; preds = %6
  %9 = icmp sgt i64 %2, -1
  br i1 %9, label %10, label %115

10:                                               ; preds = %8
  %11 = fcmp oeq double %0, 0x7FF0000000000000
  br i1 %11, label %115, label %12

12:                                               ; preds = %10
  %13 = icmp ult i32 %4, 1048576
  %14 = fmul double %0, 0x4350000000000000
  %15 = bitcast double %14 to i64
  %16 = lshr i64 %15, 32
  %17 = trunc i64 %16 to i32
  %18 = select i1 %13, i32 %17, i32 %4
  %19 = select i1 %13, double %14, double %0
  %20 = lshr i32 %18, 20
  %21 = and i32 %18, 1048575
  %22 = add nuw nsw i32 %21, 614244
  %23 = and i32 %22, 1048576
  %24 = or disjoint i32 %23, %21
  %25 = xor i32 %24, 1072693248
  %26 = zext nneg i32 %25 to i64
  %27 = shl nuw nsw i64 %26, 32
  %28 = bitcast double %19 to i64
  %29 = and i64 %28, 4294967295
  %30 = or disjoint i64 %27, %29
  %31 = bitcast i64 %30 to double
  %32 = lshr i32 %22, 20
  %33 = select i1 %13, i32 -1077, i32 -1023
  %34 = add nsw i32 %33, %20
  %35 = add nsw i32 %34, %32
  %36 = fadd double %31, -1.000000e+00
  %37 = sitofp i32 %35 to double
  %38 = add i32 %18, 2
  %39 = and i32 %38, 1048575
  %40 = icmp ult i32 %39, 3
  br i1 %40, label %41, label %61

41:                                               ; preds = %12
  %42 = fcmp oeq double %36, 0.000000e+00
  br i1 %42, label %43, label %47

43:                                               ; preds = %41
  %44 = fmul double %37, 0x3FE62E42FEE00000
  %45 = fmul double %37, 0x3DEA39EF35793C76
  %46 = fadd double %44, %45
  br label %115

47:                                               ; preds = %41
  %48 = fmul double %36, %36
  %49 = fmul double %36, 0x3FD5555555555555
  %50 = fsub double 5.000000e-01, %49
  %51 = fmul double %48, %50
  %52 = icmp eq i32 %35, 0
  br i1 %52, label %53, label %55

53:                                               ; preds = %47
  %54 = fsub double %36, %51
  br label %115

55:                                               ; preds = %47
  %56 = fmul double %37, 0x3FE62E42FEE00000
  %57 = fmul double %37, 0x3DEA39EF35793C76
  %58 = fsub double %51, %57
  %59 = fsub double %58, %36
  %60 = fsub double %56, %59
  br label %115

61:                                               ; preds = %12
  %62 = fadd double %36, 2.000000e+00
  %63 = fdiv double %36, %62
  %64 = fmul double %63, %63
  %65 = add nsw i32 %21, -398458
  %66 = fmul double %64, %64
  %67 = sub nsw i32 440401, %21
  %68 = fmul double %66, 0x3FC39A09D078C69F
  %69 = fadd double %68, 0x3FCC71C51D8E78AF
  %70 = fmul double %66, %69
  %71 = fadd double %70, 0x3FD999999997FA04
  %72 = fmul double %66, %71
  %73 = fmul double %66, 0x3FC2F112DF3E5244
  %74 = fadd double %73, 0x3FC7466496CB03DE
  %75 = fmul double %66, %74
  %76 = fadd double %75, 0x3FD2492494229359
  %77 = fmul double %66, %76
  %78 = fadd double %77, 0x3FE5555555555593
  %79 = fmul double %64, %78
  %80 = or i32 %65, %67
  %81 = fadd double %72, %79
  %82 = icmp sgt i32 %80, 0
  br i1 %82, label %83, label %101

83:                                               ; preds = %61
  %84 = fmul double %36, 5.000000e-01
  %85 = fmul double %36, %84
  %86 = icmp eq i32 %35, 0
  br i1 %86, label %87, label %92

87:                                               ; preds = %83
  %88 = fadd double %85, %81
  %89 = fmul double %63, %88
  %90 = fsub double %89, %85
  %91 = fadd double %36, %90
  br label %115

92:                                               ; preds = %83
  %93 = fmul double %37, 0x3FE62E42FEE00000
  %94 = fadd double %85, %81
  %95 = fmul double %63, %94
  %96 = fmul double %37, 0x3DEA39EF35793C76
  %97 = fadd double %96, %95
  %98 = fsub double %85, %97
  %99 = fsub double %98, %36
  %100 = fsub double %93, %99
  br label %115

101:                                              ; preds = %61
  %102 = icmp eq i32 %35, 0
  br i1 %102, label %103, label %107

103:                                              ; preds = %101
  %104 = fsub double %36, %81
  %105 = fmul double %63, %104
  %106 = fsub double %36, %105
  br label %115

107:                                              ; preds = %101
  %108 = fmul double %37, 0x3FE62E42FEE00000
  %109 = fsub double %36, %81
  %110 = fmul double %63, %109
  %111 = fmul double %37, 0x3DEA39EF35793C76
  %112 = fsub double %110, %111
  %113 = fsub double %112, %36
  %114 = fsub double %108, %113
  br label %115

115:                                              ; preds = %8, %6, %43, %55, %53, %103, %107, %87, %92, %10, %1
  %116 = phi double [ %0, %1 ], [ 0x7FF0000000000000, %10 ], [ %46, %43 ], [ %54, %53 ], [ %60, %55 ], [ %91, %87 ], [ %100, %92 ], [ %106, %103 ], [ %114, %107 ], [ 0xFFF0000000000000, %6 ], [ 0x7FF8000000000000, %8 ]
  ret double %116
}

define internal double @dovy_gpu_log2(double noundef %0) {
  %2 = tail call i1 @llvm.is.fpclass.f64(double %0, i32 639)
  br i1 %2, label %3, label %117

3:                                                ; preds = %1
  %4 = bitcast double %0 to i64
  %5 = lshr i64 %4, 32
  %6 = trunc i64 %5 to i32
  %7 = fcmp ord double %0, 0.000000e+00
  br i1 %7, label %8, label %253

8:                                                ; preds = %3
  %9 = fcmp oeq double %0, 0.000000e+00
  br i1 %9, label %253, label %10

10:                                               ; preds = %8
  %11 = icmp sgt i64 %4, -1
  br i1 %11, label %12, label %253

12:                                               ; preds = %10
  %13 = fcmp oeq double %0, 0x7FF0000000000000
  br i1 %13, label %253, label %14

14:                                               ; preds = %12
  %15 = icmp ult i32 %6, 1048576
  %16 = fmul double %0, 0x4350000000000000
  %17 = bitcast double %16 to i64
  %18 = lshr i64 %17, 32
  %19 = trunc i64 %18 to i32
  %20 = select i1 %15, i32 %19, i32 %6
  %21 = select i1 %15, double %16, double %0
  %22 = lshr i32 %20, 20
  %23 = and i32 %20, 1048575
  %24 = add nuw nsw i32 %23, 614244
  %25 = and i32 %24, 1048576
  %26 = or disjoint i32 %25, %23
  %27 = xor i32 %26, 1072693248
  %28 = zext nneg i32 %27 to i64
  %29 = shl nuw nsw i64 %28, 32
  %30 = bitcast double %21 to i64
  %31 = and i64 %30, 4294967295
  %32 = or disjoint i64 %29, %31
  %33 = bitcast i64 %32 to double
  %34 = lshr i32 %24, 20
  %35 = select i1 %15, i32 -1077, i32 -1023
  %36 = add nsw i32 %22, %35
  %37 = add nsw i32 %36, %34
  %38 = fadd double %33, -1.000000e+00
  %39 = sitofp i32 %37 to double
  %40 = add i32 %20, 2
  %41 = and i32 %40, 1048575
  %42 = icmp ult i32 %41, 3
  br i1 %42, label %43, label %63

43:                                               ; preds = %14
  %44 = fcmp oeq double %38, 0.000000e+00
  br i1 %44, label %45, label %49

45:                                               ; preds = %43
  %46 = fmul double %39, 0x3FE62E42FEE00000
  %47 = fmul double %39, 0x3DEA39EF35793C76
  %48 = fadd double %46, %47
  br label %253

49:                                               ; preds = %43
  %50 = fmul double %38, %38
  %51 = fmul double %38, 0x3FD5555555555555
  %52 = fsub double 5.000000e-01, %51
  %53 = fmul double %50, %52
  %54 = icmp eq i32 %37, 0
  br i1 %54, label %55, label %57

55:                                               ; preds = %49
  %56 = fsub double %38, %53
  br label %253

57:                                               ; preds = %49
  %58 = fmul double %39, 0x3FE62E42FEE00000
  %59 = fmul double %39, 0x3DEA39EF35793C76
  %60 = fsub double %53, %59
  %61 = fsub double %60, %38
  %62 = fsub double %58, %61
  br label %253

63:                                               ; preds = %14
  %64 = fadd double %38, 2.000000e+00
  %65 = fdiv double %38, %64
  %66 = fmul double %65, %65
  %67 = add nsw i32 %23, -398458
  %68 = fmul double %66, %66
  %69 = sub nsw i32 440401, %23
  %70 = fmul double %68, 0x3FC39A09D078C69F
  %71 = fadd double %70, 0x3FCC71C51D8E78AF
  %72 = fmul double %68, %71
  %73 = fadd double %72, 0x3FD999999997FA04
  %74 = fmul double %68, %73
  %75 = fmul double %68, 0x3FC2F112DF3E5244
  %76 = fadd double %75, 0x3FC7466496CB03DE
  %77 = fmul double %68, %76
  %78 = fadd double %77, 0x3FD2492494229359
  %79 = fmul double %68, %78
  %80 = fadd double %79, 0x3FE5555555555593
  %81 = fmul double %66, %80
  %82 = or i32 %67, %69
  %83 = fadd double %74, %81
  %84 = icmp sgt i32 %82, 0
  br i1 %84, label %85, label %103

85:                                               ; preds = %63
  %86 = fmul double %38, 5.000000e-01
  %87 = fmul double %38, %86
  %88 = icmp eq i32 %37, 0
  br i1 %88, label %89, label %94

89:                                               ; preds = %85
  %90 = fadd double %87, %83
  %91 = fmul double %65, %90
  %92 = fsub double %91, %87
  %93 = fadd double %38, %92
  br label %253

94:                                               ; preds = %85
  %95 = fmul double %39, 0x3FE62E42FEE00000
  %96 = fadd double %87, %83
  %97 = fmul double %65, %96
  %98 = fmul double %39, 0x3DEA39EF35793C76
  %99 = fadd double %98, %97
  %100 = fsub double %87, %99
  %101 = fsub double %100, %38
  %102 = fsub double %95, %101
  br label %253

103:                                              ; preds = %63
  %104 = icmp eq i32 %37, 0
  br i1 %104, label %105, label %109

105:                                              ; preds = %103
  %106 = fsub double %38, %83
  %107 = fmul double %65, %106
  %108 = fsub double %38, %107
  br label %253

109:                                              ; preds = %103
  %110 = fmul double %39, 0x3FE62E42FEE00000
  %111 = fsub double %38, %83
  %112 = fmul double %65, %111
  %113 = fmul double %39, 0x3DEA39EF35793C76
  %114 = fsub double %112, %113
  %115 = fsub double %114, %38
  %116 = fsub double %110, %115
  br label %253

117:                                              ; preds = %1
  %118 = fcmp olt double %0, 0x10000000000000
  %119 = fmul double %0, 0x4350000000000000
  %120 = select i1 %118, i32 -54, i32 0
  %121 = select i1 %118, double %119, double %0
  %122 = bitcast double %121 to i64
  %123 = lshr i64 %122, 52
  %124 = trunc i64 %123 to i32
  %125 = and i32 %124, 2047
  %126 = add nsw i32 %125, %120
  %127 = and i64 %122, 4503599627370495
  %128 = or disjoint i64 %127, 4607182418800017408
  %129 = bitcast i64 %128 to double
  %130 = fcmp ogt double %129, 0x3FF6A09E667F3BCD
  %131 = fmul double %129, 5.000000e-01
  %132 = select i1 %130, i32 -1022, i32 -1023
  %133 = add nsw i32 %126, %132
  %134 = select i1 %130, double %131, double %129
  %135 = sitofp i32 %133 to double
  %136 = bitcast double %134 to i64
  %137 = lshr i64 %136, 32
  %138 = trunc i64 %137 to i32
  %139 = fcmp ord double %134, 0.000000e+00
  br i1 %139, label %140, label %249

140:                                              ; preds = %117
  %141 = fcmp oeq double %134, 0.000000e+00
  br i1 %141, label %249, label %142

142:                                              ; preds = %140
  %143 = icmp sgt i64 %136, -1
  br i1 %143, label %144, label %249

144:                                              ; preds = %142
  %145 = fcmp oeq double %134, 0x7FF0000000000000
  br i1 %145, label %249, label %146

146:                                              ; preds = %144
  %147 = icmp ult i32 %138, 1048576
  %148 = fmul double %134, 0x4350000000000000
  %149 = bitcast double %148 to i64
  %150 = lshr i64 %149, 32
  %151 = trunc i64 %150 to i32
  %152 = select i1 %147, i32 %151, i32 %138
  %153 = select i1 %147, double %148, double %134
  %154 = lshr i32 %152, 20
  %155 = and i32 %152, 1048575
  %156 = add nuw nsw i32 %155, 614244
  %157 = and i32 %156, 1048576
  %158 = or disjoint i32 %157, %155
  %159 = xor i32 %158, 1072693248
  %160 = zext nneg i32 %159 to i64
  %161 = shl nuw nsw i64 %160, 32
  %162 = bitcast double %153 to i64
  %163 = and i64 %162, 4294967295
  %164 = or disjoint i64 %161, %163
  %165 = bitcast i64 %164 to double
  %166 = lshr i32 %156, 20
  %167 = select i1 %147, i32 -1077, i32 -1023
  %168 = add nsw i32 %154, %167
  %169 = add nsw i32 %168, %166
  %170 = fadd double %165, -1.000000e+00
  %171 = sitofp i32 %169 to double
  %172 = add i32 %152, 2
  %173 = and i32 %172, 1048575
  %174 = icmp ult i32 %173, 3
  br i1 %174, label %175, label %195

175:                                              ; preds = %146
  %176 = fcmp oeq double %170, 0.000000e+00
  br i1 %176, label %177, label %181

177:                                              ; preds = %175
  %178 = fmul double %171, 0x3FE62E42FEE00000
  %179 = fmul double %171, 0x3DEA39EF35793C76
  %180 = fadd double %178, %179
  br label %249

181:                                              ; preds = %175
  %182 = fmul double %170, %170
  %183 = fmul double %170, 0x3FD5555555555555
  %184 = fsub double 5.000000e-01, %183
  %185 = fmul double %182, %184
  %186 = icmp eq i32 %169, 0
  br i1 %186, label %187, label %189

187:                                              ; preds = %181
  %188 = fsub double %170, %185
  br label %249

189:                                              ; preds = %181
  %190 = fmul double %171, 0x3FE62E42FEE00000
  %191 = fmul double %171, 0x3DEA39EF35793C76
  %192 = fsub double %185, %191
  %193 = fsub double %192, %170
  %194 = fsub double %190, %193
  br label %249

195:                                              ; preds = %146
  %196 = fadd double %170, 2.000000e+00
  %197 = fdiv double %170, %196
  %198 = fmul double %197, %197
  %199 = add nsw i32 %155, -398458
  %200 = fmul double %198, %198
  %201 = sub nsw i32 440401, %155
  %202 = fmul double %200, 0x3FC39A09D078C69F
  %203 = fadd double %202, 0x3FCC71C51D8E78AF
  %204 = fmul double %200, %203
  %205 = fadd double %204, 0x3FD999999997FA04
  %206 = fmul double %200, %205
  %207 = fmul double %200, 0x3FC2F112DF3E5244
  %208 = fadd double %207, 0x3FC7466496CB03DE
  %209 = fmul double %200, %208
  %210 = fadd double %209, 0x3FD2492494229359
  %211 = fmul double %200, %210
  %212 = fadd double %211, 0x3FE5555555555593
  %213 = fmul double %198, %212
  %214 = or i32 %199, %201
  %215 = fadd double %206, %213
  %216 = icmp sgt i32 %214, 0
  br i1 %216, label %217, label %235

217:                                              ; preds = %195
  %218 = fmul double %170, 5.000000e-01
  %219 = fmul double %170, %218
  %220 = icmp eq i32 %169, 0
  br i1 %220, label %221, label %226

221:                                              ; preds = %217
  %222 = fadd double %219, %215
  %223 = fmul double %197, %222
  %224 = fsub double %223, %219
  %225 = fadd double %170, %224
  br label %249

226:                                              ; preds = %217
  %227 = fmul double %171, 0x3FE62E42FEE00000
  %228 = fadd double %219, %215
  %229 = fmul double %197, %228
  %230 = fmul double %171, 0x3DEA39EF35793C76
  %231 = fadd double %230, %229
  %232 = fsub double %219, %231
  %233 = fsub double %232, %170
  %234 = fsub double %227, %233
  br label %249

235:                                              ; preds = %195
  %236 = icmp eq i32 %169, 0
  br i1 %236, label %237, label %241

237:                                              ; preds = %235
  %238 = fsub double %170, %215
  %239 = fmul double %197, %238
  %240 = fsub double %170, %239
  br label %249

241:                                              ; preds = %235
  %242 = fmul double %171, 0x3FE62E42FEE00000
  %243 = fsub double %170, %215
  %244 = fmul double %197, %243
  %245 = fmul double %171, 0x3DEA39EF35793C76
  %246 = fsub double %244, %245
  %247 = fsub double %246, %170
  %248 = fsub double %242, %247
  br label %249

249:                                              ; preds = %117, %140, %142, %144, %177, %187, %189, %221, %226, %237, %241
  %250 = phi double [ %134, %117 ], [ 0x7FF0000000000000, %144 ], [ %180, %177 ], [ %188, %187 ], [ %194, %189 ], [ %225, %221 ], [ %234, %226 ], [ %240, %237 ], [ %248, %241 ], [ 0xFFF0000000000000, %140 ], [ 0x7FF8000000000000, %142 ]
  %251 = fmul double %250, 0x3FF71547652B82FE
  %252 = fadd double %251, %135
  br label %253

253:                                              ; preds = %109, %105, %94, %89, %57, %55, %45, %12, %10, %8, %3, %249
  %254 = phi double [ %252, %249 ], [ %0, %3 ], [ 0x7FF0000000000000, %12 ], [ %48, %45 ], [ %56, %55 ], [ %62, %57 ], [ %93, %89 ], [ %102, %94 ], [ %108, %105 ], [ %116, %109 ], [ 0xFFF0000000000000, %8 ], [ 0x7FF8000000000000, %10 ]
  ret double %254
}

define internal double @dovy_gpu_log10(double noundef %0) {
  %2 = tail call i1 @llvm.is.fpclass.f64(double %0, i32 639)
  br i1 %2, label %3, label %117

3:                                                ; preds = %1
  %4 = bitcast double %0 to i64
  %5 = lshr i64 %4, 32
  %6 = trunc i64 %5 to i32
  %7 = fcmp ord double %0, 0.000000e+00
  br i1 %7, label %8, label %256

8:                                                ; preds = %3
  %9 = fcmp oeq double %0, 0.000000e+00
  br i1 %9, label %256, label %10

10:                                               ; preds = %8
  %11 = icmp sgt i64 %4, -1
  br i1 %11, label %12, label %256

12:                                               ; preds = %10
  %13 = fcmp oeq double %0, 0x7FF0000000000000
  br i1 %13, label %256, label %14

14:                                               ; preds = %12
  %15 = icmp ult i32 %6, 1048576
  %16 = fmul double %0, 0x4350000000000000
  %17 = bitcast double %16 to i64
  %18 = lshr i64 %17, 32
  %19 = trunc i64 %18 to i32
  %20 = select i1 %15, i32 %19, i32 %6
  %21 = select i1 %15, double %16, double %0
  %22 = lshr i32 %20, 20
  %23 = and i32 %20, 1048575
  %24 = add nuw nsw i32 %23, 614244
  %25 = and i32 %24, 1048576
  %26 = or disjoint i32 %25, %23
  %27 = xor i32 %26, 1072693248
  %28 = zext nneg i32 %27 to i64
  %29 = shl nuw nsw i64 %28, 32
  %30 = bitcast double %21 to i64
  %31 = and i64 %30, 4294967295
  %32 = or disjoint i64 %29, %31
  %33 = bitcast i64 %32 to double
  %34 = lshr i32 %24, 20
  %35 = select i1 %15, i32 -1077, i32 -1023
  %36 = add nsw i32 %22, %35
  %37 = add nsw i32 %36, %34
  %38 = fadd double %33, -1.000000e+00
  %39 = sitofp i32 %37 to double
  %40 = add i32 %20, 2
  %41 = and i32 %40, 1048575
  %42 = icmp ult i32 %41, 3
  br i1 %42, label %43, label %63

43:                                               ; preds = %14
  %44 = fcmp oeq double %38, 0.000000e+00
  br i1 %44, label %45, label %49

45:                                               ; preds = %43
  %46 = fmul double %39, 0x3FE62E42FEE00000
  %47 = fmul double %39, 0x3DEA39EF35793C76
  %48 = fadd double %46, %47
  br label %256

49:                                               ; preds = %43
  %50 = fmul double %38, %38
  %51 = fmul double %38, 0x3FD5555555555555
  %52 = fsub double 5.000000e-01, %51
  %53 = fmul double %50, %52
  %54 = icmp eq i32 %37, 0
  br i1 %54, label %55, label %57

55:                                               ; preds = %49
  %56 = fsub double %38, %53
  br label %256

57:                                               ; preds = %49
  %58 = fmul double %39, 0x3FE62E42FEE00000
  %59 = fmul double %39, 0x3DEA39EF35793C76
  %60 = fsub double %53, %59
  %61 = fsub double %60, %38
  %62 = fsub double %58, %61
  br label %256

63:                                               ; preds = %14
  %64 = fadd double %38, 2.000000e+00
  %65 = fdiv double %38, %64
  %66 = fmul double %65, %65
  %67 = add nsw i32 %23, -398458
  %68 = fmul double %66, %66
  %69 = sub nsw i32 440401, %23
  %70 = fmul double %68, 0x3FC39A09D078C69F
  %71 = fadd double %70, 0x3FCC71C51D8E78AF
  %72 = fmul double %68, %71
  %73 = fadd double %72, 0x3FD999999997FA04
  %74 = fmul double %68, %73
  %75 = fmul double %68, 0x3FC2F112DF3E5244
  %76 = fadd double %75, 0x3FC7466496CB03DE
  %77 = fmul double %68, %76
  %78 = fadd double %77, 0x3FD2492494229359
  %79 = fmul double %68, %78
  %80 = fadd double %79, 0x3FE5555555555593
  %81 = fmul double %66, %80
  %82 = or i32 %67, %69
  %83 = fadd double %74, %81
  %84 = icmp sgt i32 %82, 0
  br i1 %84, label %85, label %103

85:                                               ; preds = %63
  %86 = fmul double %38, 5.000000e-01
  %87 = fmul double %38, %86
  %88 = icmp eq i32 %37, 0
  br i1 %88, label %89, label %94

89:                                               ; preds = %85
  %90 = fadd double %87, %83
  %91 = fmul double %65, %90
  %92 = fsub double %91, %87
  %93 = fadd double %38, %92
  br label %256

94:                                               ; preds = %85
  %95 = fmul double %39, 0x3FE62E42FEE00000
  %96 = fadd double %87, %83
  %97 = fmul double %65, %96
  %98 = fmul double %39, 0x3DEA39EF35793C76
  %99 = fadd double %98, %97
  %100 = fsub double %87, %99
  %101 = fsub double %100, %38
  %102 = fsub double %95, %101
  br label %256

103:                                              ; preds = %63
  %104 = icmp eq i32 %37, 0
  br i1 %104, label %105, label %109

105:                                              ; preds = %103
  %106 = fsub double %38, %83
  %107 = fmul double %65, %106
  %108 = fsub double %38, %107
  br label %256

109:                                              ; preds = %103
  %110 = fmul double %39, 0x3FE62E42FEE00000
  %111 = fsub double %38, %83
  %112 = fmul double %65, %111
  %113 = fmul double %39, 0x3DEA39EF35793C76
  %114 = fsub double %112, %113
  %115 = fsub double %114, %38
  %116 = fsub double %110, %115
  br label %256

117:                                              ; preds = %1
  %118 = fcmp olt double %0, 0x10000000000000
  %119 = fmul double %0, 0x4350000000000000
  %120 = select i1 %118, i32 -54, i32 0
  %121 = select i1 %118, double %119, double %0
  %122 = bitcast double %121 to i64
  %123 = lshr i64 %122, 52
  %124 = trunc i64 %123 to i32
  %125 = and i32 %124, 2047
  %126 = add nsw i32 %125, %120
  %127 = and i64 %122, 4503599627370495
  %128 = or disjoint i64 %127, 4607182418800017408
  %129 = bitcast i64 %128 to double
  %130 = fcmp ogt double %129, 0x3FF6A09E667F3BCD
  %131 = fmul double %129, 5.000000e-01
  %132 = select i1 %130, i32 -1022, i32 -1023
  %133 = add nsw i32 %126, %132
  %134 = select i1 %130, double %131, double %129
  %135 = sitofp i32 %133 to double
  %136 = fmul double %135, 0x3D59FEF311F12B36
  %137 = bitcast double %134 to i64
  %138 = lshr i64 %137, 32
  %139 = trunc i64 %138 to i32
  %140 = fcmp ord double %134, 0.000000e+00
  br i1 %140, label %141, label %250

141:                                              ; preds = %117
  %142 = fcmp oeq double %134, 0.000000e+00
  br i1 %142, label %250, label %143

143:                                              ; preds = %141
  %144 = icmp sgt i64 %137, -1
  br i1 %144, label %145, label %250

145:                                              ; preds = %143
  %146 = fcmp oeq double %134, 0x7FF0000000000000
  br i1 %146, label %250, label %147

147:                                              ; preds = %145
  %148 = icmp ult i32 %139, 1048576
  %149 = fmul double %134, 0x4350000000000000
  %150 = bitcast double %149 to i64
  %151 = lshr i64 %150, 32
  %152 = trunc i64 %151 to i32
  %153 = select i1 %148, i32 %152, i32 %139
  %154 = select i1 %148, double %149, double %134
  %155 = lshr i32 %153, 20
  %156 = and i32 %153, 1048575
  %157 = add nuw nsw i32 %156, 614244
  %158 = and i32 %157, 1048576
  %159 = or disjoint i32 %158, %156
  %160 = xor i32 %159, 1072693248
  %161 = zext nneg i32 %160 to i64
  %162 = shl nuw nsw i64 %161, 32
  %163 = bitcast double %154 to i64
  %164 = and i64 %163, 4294967295
  %165 = or disjoint i64 %162, %164
  %166 = bitcast i64 %165 to double
  %167 = lshr i32 %157, 20
  %168 = select i1 %148, i32 -1077, i32 -1023
  %169 = add nsw i32 %155, %168
  %170 = add nsw i32 %169, %167
  %171 = fadd double %166, -1.000000e+00
  %172 = sitofp i32 %170 to double
  %173 = add i32 %153, 2
  %174 = and i32 %173, 1048575
  %175 = icmp ult i32 %174, 3
  br i1 %175, label %176, label %196

176:                                              ; preds = %147
  %177 = fcmp oeq double %171, 0.000000e+00
  br i1 %177, label %178, label %182

178:                                              ; preds = %176
  %179 = fmul double %172, 0x3FE62E42FEE00000
  %180 = fmul double %172, 0x3DEA39EF35793C76
  %181 = fadd double %179, %180
  br label %250

182:                                              ; preds = %176
  %183 = fmul double %171, %171
  %184 = fmul double %171, 0x3FD5555555555555
  %185 = fsub double 5.000000e-01, %184
  %186 = fmul double %183, %185
  %187 = icmp eq i32 %170, 0
  br i1 %187, label %188, label %190

188:                                              ; preds = %182
  %189 = fsub double %171, %186
  br label %250

190:                                              ; preds = %182
  %191 = fmul double %172, 0x3FE62E42FEE00000
  %192 = fmul double %172, 0x3DEA39EF35793C76
  %193 = fsub double %186, %192
  %194 = fsub double %193, %171
  %195 = fsub double %191, %194
  br label %250

196:                                              ; preds = %147
  %197 = fadd double %171, 2.000000e+00
  %198 = fdiv double %171, %197
  %199 = fmul double %198, %198
  %200 = add nsw i32 %156, -398458
  %201 = fmul double %199, %199
  %202 = sub nsw i32 440401, %156
  %203 = fmul double %201, 0x3FC39A09D078C69F
  %204 = fadd double %203, 0x3FCC71C51D8E78AF
  %205 = fmul double %201, %204
  %206 = fadd double %205, 0x3FD999999997FA04
  %207 = fmul double %201, %206
  %208 = fmul double %201, 0x3FC2F112DF3E5244
  %209 = fadd double %208, 0x3FC7466496CB03DE
  %210 = fmul double %201, %209
  %211 = fadd double %210, 0x3FD2492494229359
  %212 = fmul double %201, %211
  %213 = fadd double %212, 0x3FE5555555555593
  %214 = fmul double %199, %213
  %215 = or i32 %200, %202
  %216 = fadd double %207, %214
  %217 = icmp sgt i32 %215, 0
  br i1 %217, label %218, label %236

218:                                              ; preds = %196
  %219 = fmul double %171, 5.000000e-01
  %220 = fmul double %171, %219
  %221 = icmp eq i32 %170, 0
  br i1 %221, label %222, label %227

222:                                              ; preds = %218
  %223 = fadd double %220, %216
  %224 = fmul double %198, %223
  %225 = fsub double %224, %220
  %226 = fadd double %171, %225
  br label %250

227:                                              ; preds = %218
  %228 = fmul double %172, 0x3FE62E42FEE00000
  %229 = fadd double %220, %216
  %230 = fmul double %198, %229
  %231 = fmul double %172, 0x3DEA39EF35793C76
  %232 = fadd double %231, %230
  %233 = fsub double %220, %232
  %234 = fsub double %233, %171
  %235 = fsub double %228, %234
  br label %250

236:                                              ; preds = %196
  %237 = icmp eq i32 %170, 0
  br i1 %237, label %238, label %242

238:                                              ; preds = %236
  %239 = fsub double %171, %216
  %240 = fmul double %198, %239
  %241 = fsub double %171, %240
  br label %250

242:                                              ; preds = %236
  %243 = fmul double %172, 0x3FE62E42FEE00000
  %244 = fsub double %171, %216
  %245 = fmul double %198, %244
  %246 = fmul double %172, 0x3DEA39EF35793C76
  %247 = fsub double %245, %246
  %248 = fsub double %247, %171
  %249 = fsub double %243, %248
  br label %250

250:                                              ; preds = %117, %141, %143, %145, %178, %188, %190, %222, %227, %238, %242
  %251 = phi double [ %134, %117 ], [ 0x7FF0000000000000, %145 ], [ %181, %178 ], [ %189, %188 ], [ %195, %190 ], [ %226, %222 ], [ %235, %227 ], [ %241, %238 ], [ %249, %242 ], [ 0xFFF0000000000000, %141 ], [ 0x7FF8000000000000, %143 ]
  %252 = fmul double %251, 0x3FDBCB7B1526E50E
  %253 = fadd double %136, %252
  %254 = fmul double %135, 0x3FD34413509F6000
  %255 = fadd double %254, %253
  br label %256

256:                                              ; preds = %109, %105, %94, %89, %57, %55, %45, %12, %10, %8, %3, %250
  %257 = phi double [ %255, %250 ], [ %0, %3 ], [ 0x7FF0000000000000, %12 ], [ %48, %45 ], [ %56, %55 ], [ %62, %57 ], [ %93, %89 ], [ %102, %94 ], [ %108, %105 ], [ %116, %109 ], [ 0xFFF0000000000000, %8 ], [ 0x7FF8000000000000, %10 ]
  ret double %257
}

define internal double @dovy_gpu_log1p(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %131

3:                                                ; preds = %1
  %4 = fcmp oeq double %0, -1.000000e+00
  br i1 %4, label %131, label %5

5:                                                ; preds = %3
  %6 = fcmp olt double %0, -1.000000e+00
  br i1 %6, label %131, label %7

7:                                                ; preds = %5
  %8 = fcmp oeq double %0, 0x7FF0000000000000
  br i1 %8, label %131, label %9

9:                                                ; preds = %7
  %10 = fadd double %0, 1.000000e+00
  %11 = fcmp oeq double %10, 1.000000e+00
  br i1 %11, label %131, label %12

12:                                               ; preds = %9
  %13 = bitcast double %10 to i64
  %14 = lshr i64 %13, 32
  %15 = trunc i64 %14 to i32
  %16 = fcmp ord double %10, 0.000000e+00
  br i1 %16, label %17, label %126

17:                                               ; preds = %12
  %18 = fcmp oeq double %10, 0.000000e+00
  br i1 %18, label %126, label %19

19:                                               ; preds = %17
  %20 = icmp sgt i64 %13, -1
  br i1 %20, label %21, label %126

21:                                               ; preds = %19
  %22 = fcmp oeq double %10, 0x7FF0000000000000
  br i1 %22, label %126, label %23

23:                                               ; preds = %21
  %24 = icmp ult i32 %15, 1048576
  %25 = fmul double %10, 0x4350000000000000
  %26 = bitcast double %25 to i64
  %27 = lshr i64 %26, 32
  %28 = trunc i64 %27 to i32
  %29 = select i1 %24, i32 %28, i32 %15
  %30 = select i1 %24, double %25, double %10
  %31 = lshr i32 %29, 20
  %32 = and i32 %29, 1048575
  %33 = add nuw nsw i32 %32, 614244
  %34 = and i32 %33, 1048576
  %35 = or disjoint i32 %34, %32
  %36 = xor i32 %35, 1072693248
  %37 = zext nneg i32 %36 to i64
  %38 = shl nuw nsw i64 %37, 32
  %39 = bitcast double %30 to i64
  %40 = and i64 %39, 4294967295
  %41 = or disjoint i64 %38, %40
  %42 = bitcast i64 %41 to double
  %43 = lshr i32 %33, 20
  %44 = select i1 %24, i32 -1077, i32 -1023
  %45 = add nsw i32 %31, %44
  %46 = add nsw i32 %45, %43
  %47 = fadd double %42, -1.000000e+00
  %48 = sitofp i32 %46 to double
  %49 = add i32 %29, 2
  %50 = and i32 %49, 1048575
  %51 = icmp ult i32 %50, 3
  br i1 %51, label %52, label %72

52:                                               ; preds = %23
  %53 = fcmp oeq double %47, 0.000000e+00
  br i1 %53, label %54, label %58

54:                                               ; preds = %52
  %55 = fmul double %48, 0x3FE62E42FEE00000
  %56 = fmul double %48, 0x3DEA39EF35793C76
  %57 = fadd double %55, %56
  br label %126

58:                                               ; preds = %52
  %59 = fmul double %47, %47
  %60 = fmul double %47, 0x3FD5555555555555
  %61 = fsub double 5.000000e-01, %60
  %62 = fmul double %59, %61
  %63 = icmp eq i32 %46, 0
  br i1 %63, label %64, label %66

64:                                               ; preds = %58
  %65 = fsub double %47, %62
  br label %126

66:                                               ; preds = %58
  %67 = fmul double %48, 0x3FE62E42FEE00000
  %68 = fmul double %48, 0x3DEA39EF35793C76
  %69 = fsub double %62, %68
  %70 = fsub double %69, %47
  %71 = fsub double %67, %70
  br label %126

72:                                               ; preds = %23
  %73 = fadd double %47, 2.000000e+00
  %74 = fdiv double %47, %73
  %75 = fmul double %74, %74
  %76 = add nsw i32 %32, -398458
  %77 = fmul double %75, %75
  %78 = sub nsw i32 440401, %32
  %79 = fmul double %77, 0x3FC39A09D078C69F
  %80 = fadd double %79, 0x3FCC71C51D8E78AF
  %81 = fmul double %77, %80
  %82 = fadd double %81, 0x3FD999999997FA04
  %83 = fmul double %77, %82
  %84 = fmul double %77, 0x3FC2F112DF3E5244
  %85 = fadd double %84, 0x3FC7466496CB03DE
  %86 = fmul double %77, %85
  %87 = fadd double %86, 0x3FD2492494229359
  %88 = fmul double %77, %87
  %89 = fadd double %88, 0x3FE5555555555593
  %90 = fmul double %75, %89
  %91 = or i32 %76, %78
  %92 = fadd double %83, %90
  %93 = icmp sgt i32 %91, 0
  br i1 %93, label %94, label %112

94:                                               ; preds = %72
  %95 = fmul double %47, 5.000000e-01
  %96 = fmul double %47, %95
  %97 = icmp eq i32 %46, 0
  br i1 %97, label %98, label %103

98:                                               ; preds = %94
  %99 = fadd double %96, %92
  %100 = fmul double %74, %99
  %101 = fsub double %100, %96
  %102 = fadd double %47, %101
  br label %126

103:                                              ; preds = %94
  %104 = fmul double %48, 0x3FE62E42FEE00000
  %105 = fadd double %96, %92
  %106 = fmul double %74, %105
  %107 = fmul double %48, 0x3DEA39EF35793C76
  %108 = fadd double %107, %106
  %109 = fsub double %96, %108
  %110 = fsub double %109, %47
  %111 = fsub double %104, %110
  br label %126

112:                                              ; preds = %72
  %113 = icmp eq i32 %46, 0
  br i1 %113, label %114, label %118

114:                                              ; preds = %112
  %115 = fsub double %47, %92
  %116 = fmul double %74, %115
  %117 = fsub double %47, %116
  br label %126

118:                                              ; preds = %112
  %119 = fmul double %48, 0x3FE62E42FEE00000
  %120 = fsub double %47, %92
  %121 = fmul double %74, %120
  %122 = fmul double %48, 0x3DEA39EF35793C76
  %123 = fsub double %121, %122
  %124 = fsub double %123, %47
  %125 = fsub double %119, %124
  br label %126

126:                                              ; preds = %12, %17, %19, %21, %54, %64, %66, %98, %103, %114, %118
  %127 = phi double [ %10, %12 ], [ 0x7FF0000000000000, %21 ], [ %57, %54 ], [ %65, %64 ], [ %71, %66 ], [ %102, %98 ], [ %111, %103 ], [ %117, %114 ], [ %125, %118 ], [ 0xFFF0000000000000, %17 ], [ 0x7FF8000000000000, %19 ]
  %128 = fadd double %10, -1.000000e+00
  %129 = fdiv double %0, %128
  %130 = fmul double %129, %127
  br label %131

131:                                              ; preds = %5, %3, %126, %9, %7, %1
  %132 = phi double [ %0, %1 ], [ 0x7FF0000000000000, %7 ], [ %130, %126 ], [ %0, %9 ], [ 0xFFF0000000000000, %3 ], [ 0x7FF8000000000000, %5 ]
  ret double %132
}

define internal double @dovy_gpu_expm1(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %196

3:                                                ; preds = %1
  %4 = fcmp ogt double %0, 0x40862E42FEFA39EF
  br i1 %4, label %196, label %5

5:                                                ; preds = %3
  %6 = fcmp olt double %0, -4.000000e+01
  br i1 %6, label %196, label %7

7:                                                ; preds = %5
  %8 = fcmp olt double %0, 0xC0874910D52D3051
  br i1 %8, label %69, label %9

9:                                                ; preds = %7
  %10 = tail call noundef double @llvm.fabs.f64(double %0)
  %11 = fcmp olt double %10, 0x3C90000000000000
  br i1 %11, label %12, label %14

12:                                               ; preds = %9
  %13 = fadd double %0, 1.000000e+00
  br label %69

14:                                               ; preds = %9
  %15 = fmul double %0, 0x3FF71547652B82FE
  %16 = fadd double %15, 0x4338000000000000
  %17 = fadd double %16, 0xC338000000000000
  %18 = fptosi double %17 to i32
  %19 = fmul double %17, 0x3FE62E42FEE00000
  %20 = fsub double %0, %19
  %21 = fmul double %17, 0x3DEA39EF35793C76
  %22 = fsub double %20, %21
  %23 = fmul double %22, %22
  %24 = fmul double %23, 0x3E66376972BEA4D0
  %25 = fadd double %24, 0xBEBBBD41C5D26BF1
  %26 = fmul double %23, %25
  %27 = fadd double %26, 0x3F11566AAF25DE2C
  %28 = fmul double %23, %27
  %29 = fadd double %28, 0xBF66C16C16BEBD93
  %30 = fmul double %23, %29
  %31 = fadd double %30, 0x3FC555555555553E
  %32 = fmul double %23, %31
  %33 = fsub double %22, %32
  %34 = fmul double %22, %33
  %35 = fsub double 2.000000e+00, %33
  %36 = fdiv double %34, %35
  %37 = fsub double %21, %36
  %38 = fsub double %20, %37
  %39 = fadd double %38, 1.000000e+00
  %40 = icmp sgt i32 %18, 1023
  br i1 %40, label %41, label %50

41:                                               ; preds = %14
  %42 = fmul double %39, 0x7FE0000000000000
  %43 = add nsw i32 %18, -1023
  %44 = icmp ugt i32 %18, 2046
  %45 = fmul double %42, 0x7FE0000000000000
  %46 = tail call i32 @llvm.smin.i32(i32 %18, i32 3069)
  %47 = add nsw i32 %46, -2046
  %48 = select i1 %44, double %45, double %42
  %49 = select i1 %44, i32 %47, i32 %43
  br label %61

50:                                               ; preds = %14
  %51 = icmp slt i32 %18, -1022
  br i1 %51, label %52, label %61

52:                                               ; preds = %50
  %53 = fmul double %39, 0x360000000000000
  %54 = add nuw nsw i32 %18, 969
  %55 = icmp ult i32 %18, -1991
  %56 = fmul double %53, 0x360000000000000
  %57 = tail call i32 @llvm.smax.i32(i32 %18, i32 -2960)
  %58 = add nsw i32 %57, 1938
  %59 = select i1 %55, double %56, double %53
  %60 = select i1 %55, i32 %58, i32 %54
  br label %61

61:                                               ; preds = %52, %50, %41
  %62 = phi double [ %39, %50 ], [ %48, %41 ], [ %59, %52 ]
  %63 = phi i32 [ %18, %50 ], [ %49, %41 ], [ %60, %52 ]
  %64 = add nsw i32 %63, 1023
  %65 = zext nneg i32 %64 to i64
  %66 = shl nuw nsw i64 %65, 52
  %67 = bitcast i64 %66 to double
  %68 = fmul double %62, %67
  br label %69

69:                                               ; preds = %7, %12, %61
  %70 = phi double [ %13, %12 ], [ %68, %61 ], [ 0.000000e+00, %7 ]
  %71 = fcmp oeq double %70, 1.000000e+00
  br i1 %71, label %196, label %72

72:                                               ; preds = %69
  %73 = fadd double %70, -1.000000e+00
  %74 = fcmp oeq double %73, -1.000000e+00
  br i1 %74, label %196, label %75

75:                                               ; preds = %72
  %76 = tail call noundef double @llvm.fabs.f64(double %0)
  %77 = fcmp ogt double %76, 5.000000e-01
  br i1 %77, label %196, label %78

78:                                               ; preds = %75
  %79 = bitcast double %70 to i64
  %80 = lshr i64 %79, 32
  %81 = trunc i64 %80 to i32
  %82 = fcmp ord double %70, 0.000000e+00
  br i1 %82, label %83, label %192

83:                                               ; preds = %78
  %84 = fcmp oeq double %70, 0.000000e+00
  br i1 %84, label %192, label %85

85:                                               ; preds = %83
  %86 = icmp sgt i64 %79, -1
  br i1 %86, label %87, label %192

87:                                               ; preds = %85
  %88 = fcmp oeq double %70, 0x7FF0000000000000
  br i1 %88, label %192, label %89

89:                                               ; preds = %87
  %90 = icmp ult i32 %81, 1048576
  %91 = fmul double %70, 0x4350000000000000
  %92 = bitcast double %91 to i64
  %93 = lshr i64 %92, 32
  %94 = trunc i64 %93 to i32
  %95 = select i1 %90, i32 %94, i32 %81
  %96 = select i1 %90, double %91, double %70
  %97 = lshr i32 %95, 20
  %98 = and i32 %95, 1048575
  %99 = add nuw nsw i32 %98, 614244
  %100 = and i32 %99, 1048576
  %101 = or disjoint i32 %100, %98
  %102 = xor i32 %101, 1072693248
  %103 = zext nneg i32 %102 to i64
  %104 = shl nuw nsw i64 %103, 32
  %105 = bitcast double %96 to i64
  %106 = and i64 %105, 4294967295
  %107 = or disjoint i64 %104, %106
  %108 = bitcast i64 %107 to double
  %109 = lshr i32 %99, 20
  %110 = select i1 %90, i32 -1077, i32 -1023
  %111 = add nsw i32 %97, %110
  %112 = add nsw i32 %111, %109
  %113 = fadd double %108, -1.000000e+00
  %114 = sitofp i32 %112 to double
  %115 = add i32 %95, 2
  %116 = and i32 %115, 1048575
  %117 = icmp ult i32 %116, 3
  br i1 %117, label %118, label %138

118:                                              ; preds = %89
  %119 = fcmp oeq double %113, 0.000000e+00
  br i1 %119, label %120, label %124

120:                                              ; preds = %118
  %121 = fmul double %114, 0x3FE62E42FEE00000
  %122 = fmul double %114, 0x3DEA39EF35793C76
  %123 = fadd double %121, %122
  br label %192

124:                                              ; preds = %118
  %125 = fmul double %113, %113
  %126 = fmul double %113, 0x3FD5555555555555
  %127 = fsub double 5.000000e-01, %126
  %128 = fmul double %125, %127
  %129 = icmp eq i32 %112, 0
  br i1 %129, label %130, label %132

130:                                              ; preds = %124
  %131 = fsub double %113, %128
  br label %192

132:                                              ; preds = %124
  %133 = fmul double %114, 0x3FE62E42FEE00000
  %134 = fmul double %114, 0x3DEA39EF35793C76
  %135 = fsub double %128, %134
  %136 = fsub double %135, %113
  %137 = fsub double %133, %136
  br label %192

138:                                              ; preds = %89
  %139 = fadd double %113, 2.000000e+00
  %140 = fdiv double %113, %139
  %141 = fmul double %140, %140
  %142 = add nsw i32 %98, -398458
  %143 = fmul double %141, %141
  %144 = sub nsw i32 440401, %98
  %145 = fmul double %143, 0x3FC39A09D078C69F
  %146 = fadd double %145, 0x3FCC71C51D8E78AF
  %147 = fmul double %143, %146
  %148 = fadd double %147, 0x3FD999999997FA04
  %149 = fmul double %143, %148
  %150 = fmul double %143, 0x3FC2F112DF3E5244
  %151 = fadd double %150, 0x3FC7466496CB03DE
  %152 = fmul double %143, %151
  %153 = fadd double %152, 0x3FD2492494229359
  %154 = fmul double %143, %153
  %155 = fadd double %154, 0x3FE5555555555593
  %156 = fmul double %141, %155
  %157 = or i32 %142, %144
  %158 = fadd double %149, %156
  %159 = icmp sgt i32 %157, 0
  br i1 %159, label %160, label %178

160:                                              ; preds = %138
  %161 = fmul double %113, 5.000000e-01
  %162 = fmul double %113, %161
  %163 = icmp eq i32 %112, 0
  br i1 %163, label %164, label %169

164:                                              ; preds = %160
  %165 = fadd double %162, %158
  %166 = fmul double %140, %165
  %167 = fsub double %166, %162
  %168 = fadd double %113, %167
  br label %192

169:                                              ; preds = %160
  %170 = fmul double %114, 0x3FE62E42FEE00000
  %171 = fadd double %162, %158
  %172 = fmul double %140, %171
  %173 = fmul double %114, 0x3DEA39EF35793C76
  %174 = fadd double %173, %172
  %175 = fsub double %162, %174
  %176 = fsub double %175, %113
  %177 = fsub double %170, %176
  br label %192

178:                                              ; preds = %138
  %179 = icmp eq i32 %112, 0
  br i1 %179, label %180, label %184

180:                                              ; preds = %178
  %181 = fsub double %113, %158
  %182 = fmul double %140, %181
  %183 = fsub double %113, %182
  br label %192

184:                                              ; preds = %178
  %185 = fmul double %114, 0x3FE62E42FEE00000
  %186 = fsub double %113, %158
  %187 = fmul double %140, %186
  %188 = fmul double %114, 0x3DEA39EF35793C76
  %189 = fsub double %187, %188
  %190 = fsub double %189, %113
  %191 = fsub double %185, %190
  br label %192

192:                                              ; preds = %78, %83, %85, %87, %120, %130, %132, %164, %169, %180, %184
  %193 = phi double [ %70, %78 ], [ 0x7FF0000000000000, %87 ], [ %123, %120 ], [ %131, %130 ], [ %137, %132 ], [ %168, %164 ], [ %177, %169 ], [ %183, %180 ], [ %191, %184 ], [ 0xFFF0000000000000, %83 ], [ 0x7FF8000000000000, %85 ]
  %194 = fdiv double %0, %193
  %195 = fmul double %73, %194
  br label %196

196:                                              ; preds = %3, %69, %75, %72, %192, %5, %1
  %197 = phi double [ %0, %1 ], [ -1.000000e+00, %5 ], [ %0, %69 ], [ %195, %192 ], [ -1.000000e+00, %72 ], [ %73, %75 ], [ 0x7FF0000000000000, %3 ]
  ret double %197
}

define internal double @dovy_gpu_sin(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %120

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = fcmp oeq double %4, 0x7FF0000000000000
  br i1 %5, label %120, label %6

6:                                                ; preds = %3
  %7 = fcmp olt double %4, 0x3E40000000000000
  br i1 %7, label %120, label %8

8:                                                ; preds = %6
  %9 = fcmp ugt double %4, 0x3FE921FB54442D18
  br i1 %9, label %10, label %30

10:                                               ; preds = %8
  %11 = fmul double %0, 0x3FE45F306DC9C883
  %12 = fadd double %11, 0x4338000000000000
  %13 = fadd double %12, 0xC338000000000000
  %14 = fmul double %13, 0x3FF921FB54400000
  %15 = fsub double %0, %14
  %16 = fmul double %13, 0x3DD0B4611A600000
  %17 = fsub double %15, %16
  %18 = fmul double %13, 0x3BA3198A2E000000
  %19 = fsub double %17, %18
  %20 = fmul double %13, 0x397B839A252049C1
  %21 = fsub double %17, %19
  %22 = fsub double %21, %18
  %23 = fsub double %20, %22
  %24 = fsub double %19, %23
  %25 = fsub double %19, %24
  %26 = fsub double %25, %23
  %27 = fptosi double %13 to i64
  %28 = trunc i64 %27 to i32
  %29 = and i32 %28, 3
  br label %30

30:                                               ; preds = %8, %10
  %31 = phi double [ %24, %10 ], [ %0, %8 ]
  %32 = phi double [ %26, %10 ], [ 0.000000e+00, %8 ]
  %33 = phi i32 [ %29, %10 ], [ 0, %8 ]
  %34 = fmul double %31, %31
  %35 = fmul double %34, %34
  switch i32 %33, label %97 [
    i32 0, label %36
    i32 1, label %55
    i32 2, label %77
  ]

36:                                               ; preds = %30
  %37 = fmul double %34, 0x3EC71DE357B1FE7D
  %38 = fadd double %37, 0xBF2A01A019C161D5
  %39 = fmul double %34, %38
  %40 = fadd double %39, 0x3F8111111110F8A6
  %41 = fmul double %34, %35
  %42 = fmul double %34, 0x3DE5D93A5ACFD57C
  %43 = fadd double %42, 0xBE5AE5E68A2B9CEB
  %44 = fmul double %41, %43
  %45 = fadd double %44, %40
  %46 = fmul double %31, %34
  %47 = fmul double %32, 5.000000e-01
  %48 = fmul double %46, %45
  %49 = fsub double %47, %48
  %50 = fmul double %34, %49
  %51 = fsub double %50, %32
  %52 = fmul double %46, 0x3FC5555555555549
  %53 = fadd double %52, %51
  %54 = fsub double %31, %53
  br label %120

55:                                               ; preds = %30
  %56 = fmul double %34, 0x3EFA01A019CB1590
  %57 = fadd double %56, 0xBF56C16C16C15177
  %58 = fmul double %34, %57
  %59 = fadd double %58, 0x3FA555555555554C
  %60 = fmul double %34, %59
  %61 = fmul double %35, %35
  %62 = fmul double %34, 0x3DA8FAE9BE8838D4
  %63 = fsub double 0x3E21EE9EBDB4B1C4, %62
  %64 = fmul double %34, %63
  %65 = fadd double %64, 0xBE927E4F809C52AD
  %66 = fmul double %61, %65
  %67 = fadd double %60, %66
  %68 = fmul double %34, 5.000000e-01
  %69 = fsub double 1.000000e+00, %68
  %70 = fsub double 1.000000e+00, %69
  %71 = fsub double %70, %68
  %72 = fmul double %34, %67
  %73 = fmul double %31, %32
  %74 = fsub double %72, %73
  %75 = fadd double %71, %74
  %76 = fadd double %69, %75
  br label %120

77:                                               ; preds = %30
  %78 = fmul double %34, 0x3EC71DE357B1FE7D
  %79 = fadd double %78, 0xBF2A01A019C161D5
  %80 = fmul double %34, %79
  %81 = fadd double %80, 0x3F8111111110F8A6
  %82 = fmul double %34, %35
  %83 = fmul double %34, 0x3DE5D93A5ACFD57C
  %84 = fadd double %83, 0xBE5AE5E68A2B9CEB
  %85 = fmul double %82, %84
  %86 = fadd double %85, %81
  %87 = fmul double %31, %34
  %88 = fmul double %32, 5.000000e-01
  %89 = fmul double %87, %86
  %90 = fsub double %88, %89
  %91 = fmul double %34, %90
  %92 = fsub double %91, %32
  %93 = fmul double %87, 0x3FC5555555555549
  %94 = fadd double %93, %92
  %95 = fsub double %31, %94
  %96 = fneg double %95
  br label %120

97:                                               ; preds = %30
  %98 = fmul double %34, 0x3EFA01A019CB1590
  %99 = fadd double %98, 0xBF56C16C16C15177
  %100 = fmul double %34, %99
  %101 = fadd double %100, 0x3FA555555555554C
  %102 = fmul double %34, %101
  %103 = fmul double %35, %35
  %104 = fmul double %34, 0x3DA8FAE9BE8838D4
  %105 = fsub double 0x3E21EE9EBDB4B1C4, %104
  %106 = fmul double %34, %105
  %107 = fadd double %106, 0xBE927E4F809C52AD
  %108 = fmul double %103, %107
  %109 = fadd double %102, %108
  %110 = fmul double %34, 5.000000e-01
  %111 = fsub double 1.000000e+00, %110
  %112 = fsub double 1.000000e+00, %111
  %113 = fsub double %112, %110
  %114 = fmul double %34, %109
  %115 = fmul double %31, %32
  %116 = fsub double %114, %115
  %117 = fadd double %113, %116
  %118 = fadd double %111, %117
  %119 = fneg double %118
  br label %120

120:                                              ; preds = %36, %55, %77, %97, %1, %3, %6
  %121 = phi double [ %0, %6 ], [ 0x7FF8000000000000, %3 ], [ 0x7FF8000000000000, %1 ], [ %119, %97 ], [ %96, %77 ], [ %76, %55 ], [ %54, %36 ]
  ret double %121
}

define internal double @dovy_gpu_cos(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %120

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = fcmp oeq double %4, 0x7FF0000000000000
  br i1 %5, label %120, label %6

6:                                                ; preds = %3
  %7 = fcmp olt double %4, 0x3E40000000000000
  br i1 %7, label %120, label %8

8:                                                ; preds = %6
  %9 = fcmp ugt double %4, 0x3FE921FB54442D18
  br i1 %9, label %10, label %30

10:                                               ; preds = %8
  %11 = fmul double %0, 0x3FE45F306DC9C883
  %12 = fadd double %11, 0x4338000000000000
  %13 = fadd double %12, 0xC338000000000000
  %14 = fmul double %13, 0x3FF921FB54400000
  %15 = fsub double %0, %14
  %16 = fmul double %13, 0x3DD0B4611A600000
  %17 = fsub double %15, %16
  %18 = fmul double %13, 0x3BA3198A2E000000
  %19 = fsub double %17, %18
  %20 = fmul double %13, 0x397B839A252049C1
  %21 = fsub double %17, %19
  %22 = fsub double %21, %18
  %23 = fsub double %20, %22
  %24 = fsub double %19, %23
  %25 = fsub double %19, %24
  %26 = fsub double %25, %23
  %27 = fptosi double %13 to i64
  %28 = trunc i64 %27 to i32
  %29 = and i32 %28, 3
  br label %30

30:                                               ; preds = %8, %10
  %31 = phi double [ %24, %10 ], [ %0, %8 ]
  %32 = phi double [ %26, %10 ], [ 0.000000e+00, %8 ]
  %33 = phi i32 [ %29, %10 ], [ 0, %8 ]
  %34 = fmul double %31, %31
  %35 = fmul double %34, %34
  switch i32 %33, label %101 [
    i32 0, label %36
    i32 1, label %58
    i32 2, label %78
  ]

36:                                               ; preds = %30
  %37 = fmul double %34, 0x3EFA01A019CB1590
  %38 = fadd double %37, 0xBF56C16C16C15177
  %39 = fmul double %34, %38
  %40 = fadd double %39, 0x3FA555555555554C
  %41 = fmul double %34, %40
  %42 = fmul double %35, %35
  %43 = fmul double %34, 0x3DA8FAE9BE8838D4
  %44 = fsub double 0x3E21EE9EBDB4B1C4, %43
  %45 = fmul double %34, %44
  %46 = fadd double %45, 0xBE927E4F809C52AD
  %47 = fmul double %42, %46
  %48 = fadd double %41, %47
  %49 = fmul double %34, 5.000000e-01
  %50 = fsub double 1.000000e+00, %49
  %51 = fsub double 1.000000e+00, %50
  %52 = fsub double %51, %49
  %53 = fmul double %34, %48
  %54 = fmul double %31, %32
  %55 = fsub double %53, %54
  %56 = fadd double %52, %55
  %57 = fadd double %50, %56
  br label %120

58:                                               ; preds = %30
  %59 = fmul double %34, 0x3EC71DE357B1FE7D
  %60 = fadd double %59, 0xBF2A01A019C161D5
  %61 = fmul double %34, %60
  %62 = fadd double %61, 0x3F8111111110F8A6
  %63 = fmul double %34, %35
  %64 = fmul double %34, 0x3DE5D93A5ACFD57C
  %65 = fadd double %64, 0xBE5AE5E68A2B9CEB
  %66 = fmul double %63, %65
  %67 = fadd double %66, %62
  %68 = fmul double %31, %34
  %69 = fmul double %32, 5.000000e-01
  %70 = fmul double %68, %67
  %71 = fsub double %69, %70
  %72 = fmul double %34, %71
  %73 = fsub double %72, %32
  %74 = fmul double %68, 0x3FC5555555555549
  %75 = fadd double %74, %73
  %76 = fsub double %31, %75
  %77 = fneg double %76
  br label %120

78:                                               ; preds = %30
  %79 = fmul double %34, 0x3EFA01A019CB1590
  %80 = fadd double %79, 0xBF56C16C16C15177
  %81 = fmul double %34, %80
  %82 = fadd double %81, 0x3FA555555555554C
  %83 = fmul double %34, %82
  %84 = fmul double %35, %35
  %85 = fmul double %34, 0x3DA8FAE9BE8838D4
  %86 = fsub double 0x3E21EE9EBDB4B1C4, %85
  %87 = fmul double %34, %86
  %88 = fadd double %87, 0xBE927E4F809C52AD
  %89 = fmul double %84, %88
  %90 = fadd double %83, %89
  %91 = fmul double %34, 5.000000e-01
  %92 = fsub double 1.000000e+00, %91
  %93 = fsub double 1.000000e+00, %92
  %94 = fsub double %93, %91
  %95 = fmul double %34, %90
  %96 = fmul double %31, %32
  %97 = fsub double %95, %96
  %98 = fadd double %94, %97
  %99 = fadd double %92, %98
  %100 = fneg double %99
  br label %120

101:                                              ; preds = %30
  %102 = fmul double %34, 0x3EC71DE357B1FE7D
  %103 = fadd double %102, 0xBF2A01A019C161D5
  %104 = fmul double %34, %103
  %105 = fadd double %104, 0x3F8111111110F8A6
  %106 = fmul double %34, %35
  %107 = fmul double %34, 0x3DE5D93A5ACFD57C
  %108 = fadd double %107, 0xBE5AE5E68A2B9CEB
  %109 = fmul double %106, %108
  %110 = fadd double %109, %105
  %111 = fmul double %31, %34
  %112 = fmul double %32, 5.000000e-01
  %113 = fmul double %111, %110
  %114 = fsub double %112, %113
  %115 = fmul double %34, %114
  %116 = fsub double %115, %32
  %117 = fmul double %111, 0x3FC5555555555549
  %118 = fadd double %117, %116
  %119 = fsub double %31, %118
  br label %120

120:                                              ; preds = %36, %58, %78, %101, %1, %3, %6
  %121 = phi double [ 1.000000e+00, %6 ], [ 0x7FF8000000000000, %3 ], [ 0x7FF8000000000000, %1 ], [ %119, %101 ], [ %100, %78 ], [ %77, %58 ], [ %57, %36 ]
  ret double %121
}

define internal double @dovy_gpu_tan(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %80

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = fcmp oeq double %4, 0x7FF0000000000000
  br i1 %5, label %80, label %6

6:                                                ; preds = %3
  %7 = fcmp olt double %4, 0x3E40000000000000
  br i1 %7, label %80, label %8

8:                                                ; preds = %6
  %9 = fcmp ugt double %4, 0x3FE921FB54442D18
  br i1 %9, label %10, label %30

10:                                               ; preds = %8
  %11 = fmul double %0, 0x3FE45F306DC9C883
  %12 = fadd double %11, 0x4338000000000000
  %13 = fadd double %12, 0xC338000000000000
  %14 = fmul double %13, 0x3FF921FB54400000
  %15 = fsub double %0, %14
  %16 = fmul double %13, 0x3DD0B4611A600000
  %17 = fsub double %15, %16
  %18 = fmul double %13, 0x3BA3198A2E000000
  %19 = fsub double %17, %18
  %20 = fmul double %13, 0x397B839A252049C1
  %21 = fsub double %17, %19
  %22 = fsub double %21, %18
  %23 = fsub double %20, %22
  %24 = fsub double %19, %23
  %25 = fsub double %19, %24
  %26 = fsub double %25, %23
  %27 = fptosi double %13 to i64
  %28 = and i64 %27, 1
  %29 = icmp eq i64 %28, 0
  br label %30

30:                                               ; preds = %8, %10
  %31 = phi double [ %24, %10 ], [ %0, %8 ]
  %32 = phi double [ %26, %10 ], [ 0.000000e+00, %8 ]
  %33 = phi i1 [ %29, %10 ], [ true, %8 ]
  %34 = fmul double %31, %31
  %35 = fmul double %34, %34
  %36 = fmul double %34, 0x3EC71DE357B1FE7D
  %37 = fadd double %36, 0xBF2A01A019C161D5
  %38 = fmul double %34, %37
  %39 = fadd double %38, 0x3F8111111110F8A6
  %40 = fmul double %34, %35
  %41 = fmul double %34, 0x3DE5D93A5ACFD57C
  %42 = fadd double %41, 0xBE5AE5E68A2B9CEB
  %43 = fmul double %40, %42
  %44 = fadd double %43, %39
  %45 = fmul double %31, %34
  %46 = fmul double %32, 5.000000e-01
  %47 = fmul double %45, %44
  %48 = fsub double %46, %47
  %49 = fmul double %34, %48
  %50 = fsub double %49, %32
  %51 = fmul double %45, 0x3FC5555555555549
  %52 = fadd double %51, %50
  %53 = fsub double %31, %52
  %54 = fmul double %34, 0x3EFA01A019CB1590
  %55 = fadd double %54, 0xBF56C16C16C15177
  %56 = fmul double %34, %55
  %57 = fadd double %56, 0x3FA555555555554C
  %58 = fmul double %34, %57
  %59 = fmul double %35, %35
  %60 = fmul double %34, 0x3DA8FAE9BE8838D4
  %61 = fsub double 0x3E21EE9EBDB4B1C4, %60
  %62 = fmul double %34, %61
  %63 = fadd double %62, 0xBE927E4F809C52AD
  %64 = fmul double %59, %63
  %65 = fadd double %58, %64
  %66 = fmul double %34, 5.000000e-01
  %67 = fsub double 1.000000e+00, %66
  %68 = fsub double 1.000000e+00, %67
  %69 = fsub double %68, %66
  %70 = fmul double %34, %65
  %71 = fmul double %31, %32
  %72 = fsub double %70, %71
  %73 = fadd double %69, %72
  %74 = fadd double %67, %73
  br i1 %33, label %78, label %75

75:                                               ; preds = %30
  %76 = fneg double %74
  %77 = fdiv double %76, %53
  br label %80

78:                                               ; preds = %30
  %79 = fdiv double %53, %74
  br label %80

80:                                               ; preds = %75, %78, %1, %3, %6
  %81 = phi double [ %0, %6 ], [ 0x7FF8000000000000, %3 ], [ 0x7FF8000000000000, %1 ], [ %77, %75 ], [ %79, %78 ]
  ret double %81
}

define internal double @dovy_gpu_atan(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %77

3:                                                ; preds = %1
  %4 = bitcast double %0 to i64
  %5 = tail call noundef double @llvm.fabs.f64(double %0)
  %6 = fcmp ult double %5, 0x4410000000000000
  br i1 %6, label %9, label %7

7:                                                ; preds = %3
  %8 = tail call double @llvm.copysign.f64(double 0x3FF921FB54442D18, double %0)
  br label %77

9:                                                ; preds = %3
  %10 = fcmp olt double %5, 4.375000e-01
  br i1 %10, label %11, label %13

11:                                               ; preds = %9
  %12 = fcmp olt double %5, 0x3E40000000000000
  br i1 %12, label %77, label %35

13:                                               ; preds = %9
  %14 = fcmp olt double %5, 1.187500e+00
  br i1 %14, label %15, label %26

15:                                               ; preds = %13
  %16 = fcmp olt double %5, 6.875000e-01
  br i1 %16, label %17, label %22

17:                                               ; preds = %15
  %18 = fmul double %5, 2.000000e+00
  %19 = fadd double %18, -1.000000e+00
  %20 = fadd double %5, 2.000000e+00
  %21 = fdiv double %19, %20
  br label %35

22:                                               ; preds = %15
  %23 = fadd double %5, -1.000000e+00
  %24 = fadd double %5, 1.000000e+00
  %25 = fdiv double %23, %24
  br label %35

26:                                               ; preds = %13
  %27 = fcmp olt double %5, 2.437500e+00
  br i1 %27, label %28, label %33

28:                                               ; preds = %26
  %29 = fadd double %5, -1.500000e+00
  %30 = fmul double %5, 1.500000e+00
  %31 = fadd double %30, 1.000000e+00
  %32 = fdiv double %29, %31
  br label %35

33:                                               ; preds = %26
  %34 = fdiv double -1.000000e+00, %5
  br label %35

35:                                               ; preds = %11, %22, %17, %33, %28
  %36 = phi i64 [ 0, %17 ], [ 1, %22 ], [ 2, %28 ], [ 3, %33 ], [ 4294967295, %11 ]
  %37 = phi double [ %21, %17 ], [ %25, %22 ], [ %32, %28 ], [ %34, %33 ], [ %0, %11 ]
  %38 = fmul double %37, %37
  %39 = fmul double %38, %38
  %40 = fmul double %39, 0x3F90AD3AE322DA11
  %41 = fadd double %40, 0x3FA97B4B24760DEB
  %42 = fmul double %39, %41
  %43 = fadd double %42, 0x3FB10D66A0D03D51
  %44 = fmul double %39, %43
  %45 = fadd double %44, 0x3FB745CDC54C206E
  %46 = fmul double %39, %45
  %47 = fadd double %46, 0x3FC24924920083FF
  %48 = fmul double %39, %47
  %49 = fadd double %48, 0x3FD555555555550D
  %50 = fmul double %38, %49
  %51 = fmul double %39, 0x3FA2B4442C6A6C2F
  %52 = fsub double 0xBFADDE2D52DEFD9A, %51
  %53 = fmul double %39, %52
  %54 = fadd double %53, 0xBFB3B0F2AF749A6D
  %55 = fmul double %39, %54
  %56 = fadd double %55, 0xBFBC71C6FE231671
  %57 = fmul double %39, %56
  %58 = fadd double %57, 0xBFC999999998EBC4
  %59 = fmul double %39, %58
  br i1 %10, label %60, label %64

60:                                               ; preds = %35
  %61 = fadd double %59, %50
  %62 = fmul double %37, %61
  %63 = fsub double %37, %62
  br label %77

64:                                               ; preds = %35
  %65 = getelementptr inbounds [4 x double], ptr @dovy_gpu_atan.atanhi, i64 0, i64 %36
  %66 = load double, ptr %65, align 8
  %67 = fadd double %59, %50
  %68 = fmul double %37, %67
  %69 = getelementptr inbounds [4 x double], ptr @dovy_gpu_atan.atanlo, i64 0, i64 %36
  %70 = load double, ptr %69, align 8
  %71 = fsub double %68, %70
  %72 = fsub double %71, %37
  %73 = fsub double %66, %72
  %74 = fneg double %73
  %75 = icmp slt i64 %4, 0
  %76 = select i1 %75, double %74, double %73
  br label %77

77:                                               ; preds = %7, %11, %64, %60, %1
  %78 = phi double [ %0, %1 ], [ %8, %7 ], [ %0, %11 ], [ %63, %60 ], [ %76, %64 ]
  ret double %78
}

define internal double @dovy_gpu_atan2(double noundef %0, double noundef %1) {
  %3 = fcmp ord double %0, %1
  br i1 %3, label %6, label %4

4:                                                ; preds = %2
  %5 = fadd double %0, %1
  br label %214

6:                                                ; preds = %2
  %7 = fcmp oeq double %1, 1.000000e+00
  br i1 %7, label %8, label %84

8:                                                ; preds = %6
  %9 = fcmp ord double %0, 0.000000e+00
  br i1 %9, label %10, label %214

10:                                               ; preds = %8
  %11 = bitcast double %0 to i64
  %12 = tail call noundef double @llvm.fabs.f64(double %0)
  %13 = fcmp ult double %12, 0x4410000000000000
  br i1 %13, label %16, label %14

14:                                               ; preds = %10
  %15 = tail call double @llvm.copysign.f64(double 0x3FF921FB54442D18, double %0)
  br label %214

16:                                               ; preds = %10
  %17 = fcmp olt double %12, 4.375000e-01
  br i1 %17, label %18, label %20

18:                                               ; preds = %16
  %19 = fcmp olt double %12, 0x3E40000000000000
  br i1 %19, label %214, label %42

20:                                               ; preds = %16
  %21 = fcmp olt double %12, 1.187500e+00
  br i1 %21, label %22, label %33

22:                                               ; preds = %20
  %23 = fcmp olt double %12, 6.875000e-01
  br i1 %23, label %24, label %29

24:                                               ; preds = %22
  %25 = fmul double %12, 2.000000e+00
  %26 = fadd double %25, -1.000000e+00
  %27 = fadd double %12, 2.000000e+00
  %28 = fdiv double %26, %27
  br label %42

29:                                               ; preds = %22
  %30 = fadd double %12, -1.000000e+00
  %31 = fadd double %12, 1.000000e+00
  %32 = fdiv double %30, %31
  br label %42

33:                                               ; preds = %20
  %34 = fcmp olt double %12, 2.437500e+00
  br i1 %34, label %35, label %40

35:                                               ; preds = %33
  %36 = fadd double %12, -1.500000e+00
  %37 = fmul double %12, 1.500000e+00
  %38 = fadd double %37, 1.000000e+00
  %39 = fdiv double %36, %38
  br label %42

40:                                               ; preds = %33
  %41 = fdiv double -1.000000e+00, %12
  br label %42

42:                                               ; preds = %40, %35, %29, %24, %18
  %43 = phi i64 [ 0, %24 ], [ 1, %29 ], [ 2, %35 ], [ 3, %40 ], [ 4294967295, %18 ]
  %44 = phi double [ %28, %24 ], [ %32, %29 ], [ %39, %35 ], [ %41, %40 ], [ %0, %18 ]
  %45 = fmul double %44, %44
  %46 = fmul double %45, %45
  %47 = fmul double %46, 0x3F90AD3AE322DA11
  %48 = fadd double %47, 0x3FA97B4B24760DEB
  %49 = fmul double %46, %48
  %50 = fadd double %49, 0x3FB10D66A0D03D51
  %51 = fmul double %46, %50
  %52 = fadd double %51, 0x3FB745CDC54C206E
  %53 = fmul double %46, %52
  %54 = fadd double %53, 0x3FC24924920083FF
  %55 = fmul double %46, %54
  %56 = fadd double %55, 0x3FD555555555550D
  %57 = fmul double %45, %56
  %58 = fmul double %46, 0x3FA2B4442C6A6C2F
  %59 = fsub double 0xBFADDE2D52DEFD9A, %58
  %60 = fmul double %46, %59
  %61 = fadd double %60, 0xBFB3B0F2AF749A6D
  %62 = fmul double %46, %61
  %63 = fadd double %62, 0xBFBC71C6FE231671
  %64 = fmul double %46, %63
  %65 = fadd double %64, 0xBFC999999998EBC4
  %66 = fmul double %46, %65
  br i1 %17, label %67, label %71

67:                                               ; preds = %42
  %68 = fadd double %66, %57
  %69 = fmul double %44, %68
  %70 = fsub double %44, %69
  br label %214

71:                                               ; preds = %42
  %72 = getelementptr inbounds [4 x double], ptr @dovy_gpu_atan.atanhi, i64 0, i64 %43
  %73 = load double, ptr %72, align 8
  %74 = fadd double %66, %57
  %75 = fmul double %44, %74
  %76 = getelementptr inbounds [4 x double], ptr @dovy_gpu_atan.atanlo, i64 0, i64 %43
  %77 = load double, ptr %76, align 8
  %78 = fsub double %75, %77
  %79 = fsub double %78, %44
  %80 = fsub double %73, %79
  %81 = fneg double %80
  %82 = icmp slt i64 %11, 0
  %83 = select i1 %82, double %81, double %80
  br label %214

84:                                               ; preds = %6
  %85 = fcmp oeq double %0, 0.000000e+00
  br i1 %85, label %86, label %94

86:                                               ; preds = %84
  %87 = bitcast double %1 to i64
  %88 = bitcast double %0 to i64
  %89 = and i64 %88, -9223372036854775808
  %90 = or disjoint i64 %89, 4614256656552045848
  %91 = bitcast i64 %90 to double
  %92 = icmp slt i64 %87, 0
  %93 = select i1 %92, double %91, double %0
  br label %214

94:                                               ; preds = %84
  %95 = fcmp oeq double %1, 0.000000e+00
  br i1 %95, label %96, label %101

96:                                               ; preds = %94
  %97 = bitcast double %0 to i64
  %98 = and i64 %97, -9223372036854775808
  %99 = or disjoint i64 %98, 4609753056924675352
  %100 = bitcast i64 %99 to double
  br label %214

101:                                              ; preds = %94
  %102 = tail call noundef double @llvm.fabs.f64(double %1)
  %103 = fcmp oeq double %102, 0x7FF0000000000000
  %104 = tail call noundef double @llvm.fabs.f64(double %0)
  %105 = fcmp oeq double %104, 0x7FF0000000000000
  br i1 %103, label %106, label %120

106:                                              ; preds = %101
  %107 = bitcast double %1 to i64
  %108 = bitcast double %0 to i64
  %109 = and i64 %108, -9223372036854775808
  br i1 %105, label %110, label %115

110:                                              ; preds = %106
  %111 = icmp sgt i64 %107, -1
  %112 = select i1 %111, i64 4605249457297304856, i64 4612488097114038738
  %113 = or disjoint i64 %112, %109
  %114 = bitcast i64 %113 to double
  br label %214

115:                                              ; preds = %106
  %116 = icmp slt i64 %107, 0
  %117 = select i1 %116, i64 4614256656552045848, i64 0
  %118 = or disjoint i64 %117, %109
  %119 = bitcast i64 %118 to double
  br label %214

120:                                              ; preds = %101
  br i1 %105, label %121, label %126

121:                                              ; preds = %120
  %122 = bitcast double %0 to i64
  %123 = and i64 %122, -9223372036854775808
  %124 = or disjoint i64 %123, 4609753056924675352
  %125 = bitcast i64 %124 to double
  br label %214

126:                                              ; preds = %120
  %127 = fdiv double %0, %1
  %128 = tail call noundef double @llvm.fabs.f64(double %127)
  %129 = fcmp ord double %127, 0.000000e+00
  br i1 %129, label %130, label %201

130:                                              ; preds = %126
  %131 = bitcast double %128 to i64
  %132 = fcmp ult double %128, 0x4410000000000000
  br i1 %132, label %133, label %201

133:                                              ; preds = %130
  %134 = fcmp olt double %128, 4.375000e-01
  br i1 %134, label %135, label %137

135:                                              ; preds = %133
  %136 = fcmp olt double %128, 0x3E40000000000000
  br i1 %136, label %201, label %159

137:                                              ; preds = %133
  %138 = fcmp olt double %128, 1.187500e+00
  br i1 %138, label %139, label %150

139:                                              ; preds = %137
  %140 = fcmp olt double %128, 6.875000e-01
  br i1 %140, label %141, label %146

141:                                              ; preds = %139
  %142 = fmul double %128, 2.000000e+00
  %143 = fadd double %142, -1.000000e+00
  %144 = fadd double %128, 2.000000e+00
  %145 = fdiv double %143, %144
  br label %159

146:                                              ; preds = %139
  %147 = fadd double %128, -1.000000e+00
  %148 = fadd double %128, 1.000000e+00
  %149 = fdiv double %147, %148
  br label %159

150:                                              ; preds = %137
  %151 = fcmp olt double %128, 2.437500e+00
  br i1 %151, label %152, label %157

152:                                              ; preds = %150
  %153 = fadd double %128, -1.500000e+00
  %154 = fmul double %128, 1.500000e+00
  %155 = fadd double %154, 1.000000e+00
  %156 = fdiv double %153, %155
  br label %159

157:                                              ; preds = %150
  %158 = fdiv double -1.000000e+00, %128
  br label %159

159:                                              ; preds = %157, %152, %146, %141, %135
  %160 = phi i64 [ 0, %141 ], [ 1, %146 ], [ 2, %152 ], [ 3, %157 ], [ 4294967295, %135 ]
  %161 = phi double [ %145, %141 ], [ %149, %146 ], [ %156, %152 ], [ %158, %157 ], [ %128, %135 ]
  %162 = fmul double %161, %161
  %163 = fmul double %162, %162
  %164 = fmul double %163, 0x3F90AD3AE322DA11
  %165 = fadd double %164, 0x3FA97B4B24760DEB
  %166 = fmul double %163, %165
  %167 = fadd double %166, 0x3FB10D66A0D03D51
  %168 = fmul double %163, %167
  %169 = fadd double %168, 0x3FB745CDC54C206E
  %170 = fmul double %163, %169
  %171 = fadd double %170, 0x3FC24924920083FF
  %172 = fmul double %163, %171
  %173 = fadd double %172, 0x3FD555555555550D
  %174 = fmul double %162, %173
  %175 = fmul double %163, 0x3FA2B4442C6A6C2F
  %176 = fsub double 0xBFADDE2D52DEFD9A, %175
  %177 = fmul double %163, %176
  %178 = fadd double %177, 0xBFB3B0F2AF749A6D
  %179 = fmul double %163, %178
  %180 = fadd double %179, 0xBFBC71C6FE231671
  %181 = fmul double %163, %180
  %182 = fadd double %181, 0xBFC999999998EBC4
  %183 = fmul double %163, %182
  br i1 %134, label %184, label %188

184:                                              ; preds = %159
  %185 = fadd double %183, %174
  %186 = fmul double %161, %185
  %187 = fsub double %161, %186
  br label %201

188:                                              ; preds = %159
  %189 = getelementptr inbounds [4 x double], ptr @dovy_gpu_atan.atanhi, i64 0, i64 %160
  %190 = load double, ptr %189, align 8
  %191 = fadd double %183, %174
  %192 = fmul double %161, %191
  %193 = getelementptr inbounds [4 x double], ptr @dovy_gpu_atan.atanlo, i64 0, i64 %160
  %194 = load double, ptr %193, align 8
  %195 = fsub double %192, %194
  %196 = fsub double %195, %161
  %197 = fsub double %190, %196
  %198 = fneg double %197
  %199 = icmp slt i64 %131, 0
  %200 = select i1 %199, double %198, double %197
  br label %201

201:                                              ; preds = %130, %126, %135, %184, %188
  %202 = phi double [ %128, %126 ], [ %128, %135 ], [ %187, %184 ], [ %200, %188 ], [ 0x3FF921FB54442D18, %130 ]
  %203 = bitcast double %1 to i64
  %204 = fadd double %202, 0xBCA1A62633145C07
  %205 = fsub double 0x400921FB54442D18, %204
  %206 = icmp slt i64 %203, 0
  %207 = select i1 %206, double %205, double %202
  %208 = tail call double @llvm.fabs.f64(double %207)
  %209 = bitcast double %208 to i64
  %210 = bitcast double %0 to i64
  %211 = and i64 %210, -9223372036854775808
  %212 = or disjoint i64 %211, %209
  %213 = bitcast i64 %212 to double
  br label %214

214:                                              ; preds = %86, %71, %67, %18, %14, %8, %96, %110, %115, %121, %201, %4
  %215 = phi double [ %5, %4 ], [ %100, %96 ], [ %114, %110 ], [ %119, %115 ], [ %125, %121 ], [ %213, %201 ], [ %0, %8 ], [ %15, %14 ], [ %0, %18 ], [ %70, %67 ], [ %83, %71 ], [ %93, %86 ]
  ret double %215
}

define internal double @dovy_gpu_asin(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %12

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = fcmp ogt double %4, 1.000000e+00
  br i1 %5, label %12, label %6

6:                                                ; preds = %3
  %7 = fsub double 1.000000e+00, %0
  %8 = fadd double %0, 1.000000e+00
  %9 = fmul double %7, %8
  %10 = tail call double @llvm.sqrt.f64(double %9)
  %11 = tail call double @dovy_gpu_atan2(double noundef %0, double noundef %10)
  br label %12

12:                                               ; preds = %3, %1, %6
  %13 = phi double [ %11, %6 ], [ %0, %1 ], [ 0x7FF8000000000000, %3 ]
  ret double %13
}

define internal double @dovy_gpu_acos(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %12

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = fcmp ogt double %4, 1.000000e+00
  br i1 %5, label %12, label %6

6:                                                ; preds = %3
  %7 = fsub double 1.000000e+00, %0
  %8 = fadd double %0, 1.000000e+00
  %9 = fmul double %7, %8
  %10 = tail call double @llvm.sqrt.f64(double %9)
  %11 = tail call double @dovy_gpu_atan2(double noundef %10, double noundef %0)
  br label %12

12:                                               ; preds = %3, %1, %6
  %13 = phi double [ %11, %6 ], [ %0, %1 ], [ 0x7FF8000000000000, %3 ]
  ret double %13
}

define internal double @dovy_gpu_sinh(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %98

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = bitcast double %0 to i64
  %6 = and i64 %5, -9223372036854775808
  %7 = or disjoint i64 %6, 4602678819172646912
  %8 = bitcast i64 %7 to double
  %9 = fcmp olt double %4, 0x3E30000000000000
  br i1 %9, label %98, label %10

10:                                               ; preds = %3
  %11 = fcmp olt double %4, 7.090000e+02
  br i1 %11, label %12, label %28

12:                                               ; preds = %10
  %13 = tail call double @dovy_gpu_expm1(double noundef %4)
  %14 = fcmp olt double %4, 1.000000e+00
  br i1 %14, label %15, label %21

15:                                               ; preds = %12
  %16 = fmul double %13, 2.000000e+00
  %17 = fmul double %13, %13
  %18 = fadd double %13, 1.000000e+00
  %19 = fdiv double %17, %18
  %20 = fsub double %16, %19
  br label %25

21:                                               ; preds = %12
  %22 = fadd double %13, 1.000000e+00
  %23 = fdiv double %13, %22
  %24 = fadd double %13, %23
  br label %25

25:                                               ; preds = %21, %15
  %26 = phi double [ %20, %15 ], [ %24, %21 ]
  %27 = fmul double %26, %8
  br label %98

28:                                               ; preds = %10
  %29 = fmul double %4, 5.000000e-01
  %30 = fcmp ord double %29, 0.000000e+00
  br i1 %30, label %31, label %94

31:                                               ; preds = %28
  %32 = fcmp ogt double %29, 0x40862E42FEFA39EF
  br i1 %32, label %94, label %33

33:                                               ; preds = %31
  %34 = fcmp olt double %29, 0xC0874910D52D3051
  br i1 %34, label %94, label %35

35:                                               ; preds = %33
  %36 = fcmp olt double %29, 0x3C90000000000000
  br i1 %36, label %37, label %39

37:                                               ; preds = %35
  %38 = fadd double %29, 1.000000e+00
  br label %94

39:                                               ; preds = %35
  %40 = fmul double %29, 0x3FF71547652B82FE
  %41 = fadd double %40, 0x4338000000000000
  %42 = fadd double %41, 0xC338000000000000
  %43 = fptosi double %42 to i32
  %44 = fmul double %42, 0x3FE62E42FEE00000
  %45 = fsub double %29, %44
  %46 = fmul double %42, 0x3DEA39EF35793C76
  %47 = fsub double %45, %46
  %48 = fmul double %47, %47
  %49 = fmul double %48, 0x3E66376972BEA4D0
  %50 = fadd double %49, 0xBEBBBD41C5D26BF1
  %51 = fmul double %48, %50
  %52 = fadd double %51, 0x3F11566AAF25DE2C
  %53 = fmul double %48, %52
  %54 = fadd double %53, 0xBF66C16C16BEBD93
  %55 = fmul double %48, %54
  %56 = fadd double %55, 0x3FC555555555553E
  %57 = fmul double %48, %56
  %58 = fsub double %47, %57
  %59 = fmul double %47, %58
  %60 = fsub double 2.000000e+00, %58
  %61 = fdiv double %59, %60
  %62 = fsub double %46, %61
  %63 = fsub double %45, %62
  %64 = fadd double %63, 1.000000e+00
  %65 = icmp sgt i32 %43, 1023
  br i1 %65, label %66, label %75

66:                                               ; preds = %39
  %67 = fmul double %64, 0x7FE0000000000000
  %68 = add nsw i32 %43, -1023
  %69 = icmp ugt i32 %43, 2046
  %70 = fmul double %67, 0x7FE0000000000000
  %71 = tail call i32 @llvm.smin.i32(i32 %43, i32 3069)
  %72 = add nsw i32 %71, -2046
  %73 = select i1 %69, double %70, double %67
  %74 = select i1 %69, i32 %72, i32 %68
  br label %86

75:                                               ; preds = %39
  %76 = icmp slt i32 %43, -1022
  br i1 %76, label %77, label %86

77:                                               ; preds = %75
  %78 = fmul double %64, 0x360000000000000
  %79 = add nuw nsw i32 %43, 969
  %80 = icmp ult i32 %43, -1991
  %81 = fmul double %78, 0x360000000000000
  %82 = tail call i32 @llvm.smax.i32(i32 %43, i32 -2960)
  %83 = add nsw i32 %82, 1938
  %84 = select i1 %80, double %81, double %78
  %85 = select i1 %80, i32 %83, i32 %79
  br label %86

86:                                               ; preds = %77, %75, %66
  %87 = phi double [ %64, %75 ], [ %73, %66 ], [ %84, %77 ]
  %88 = phi i32 [ %43, %75 ], [ %74, %66 ], [ %85, %77 ]
  %89 = add nsw i32 %88, 1023
  %90 = zext nneg i32 %89 to i64
  %91 = shl nuw nsw i64 %90, 52
  %92 = bitcast i64 %91 to double
  %93 = fmul double %87, %92
  br label %94

94:                                               ; preds = %28, %31, %33, %37, %86
  %95 = phi double [ %38, %37 ], [ %93, %86 ], [ %29, %28 ], [ 0.000000e+00, %33 ], [ 0x7FF0000000000000, %31 ]
  %96 = fmul double %95, %8
  %97 = fmul double %95, %96
  br label %98

98:                                               ; preds = %25, %94, %3, %1
  %99 = phi double [ %0, %1 ], [ %27, %25 ], [ %97, %94 ], [ %0, %3 ]
  ret double %99
}

define internal double @dovy_gpu_cosh(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %153

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = fcmp olt double %4, 0x3E30000000000000
  br i1 %5, label %153, label %6

6:                                                ; preds = %3
  %7 = fcmp olt double %4, 5.000000e-01
  br i1 %7, label %8, label %15

8:                                                ; preds = %6
  %9 = tail call double @dovy_gpu_expm1(double noundef %4)
  %10 = fmul double %9, %9
  %11 = fadd double %9, 1.000000e+00
  %12 = fmul double %11, 2.000000e+00
  %13 = fdiv double %10, %12
  %14 = fadd double %13, 1.000000e+00
  br label %153

15:                                               ; preds = %6
  %16 = fcmp olt double %4, 7.090000e+02
  br i1 %16, label %17, label %83

17:                                               ; preds = %15
  %18 = fcmp ogt double %4, 0x40862E42FEFA39EF
  br i1 %18, label %78, label %19

19:                                               ; preds = %17
  %20 = fcmp olt double %4, 0x3C90000000000000
  br i1 %20, label %21, label %23

21:                                               ; preds = %19
  %22 = fadd double %4, 1.000000e+00
  br label %78

23:                                               ; preds = %19
  %24 = fmul double %4, 0x3FF71547652B82FE
  %25 = fadd double %24, 0x4338000000000000
  %26 = fadd double %25, 0xC338000000000000
  %27 = fptosi double %26 to i32
  %28 = fmul double %26, 0x3FE62E42FEE00000
  %29 = fsub double %4, %28
  %30 = fmul double %26, 0x3DEA39EF35793C76
  %31 = fsub double %29, %30
  %32 = fmul double %31, %31
  %33 = fmul double %32, 0x3E66376972BEA4D0
  %34 = fadd double %33, 0xBEBBBD41C5D26BF1
  %35 = fmul double %32, %34
  %36 = fadd double %35, 0x3F11566AAF25DE2C
  %37 = fmul double %32, %36
  %38 = fadd double %37, 0xBF66C16C16BEBD93
  %39 = fmul double %32, %38
  %40 = fadd double %39, 0x3FC555555555553E
  %41 = fmul double %32, %40
  %42 = fsub double %31, %41
  %43 = fmul double %31, %42
  %44 = fsub double 2.000000e+00, %42
  %45 = fdiv double %43, %44
  %46 = fsub double %45, %30
  %47 = fadd double %29, %46
  %48 = fadd double %47, 1.000000e+00
  %49 = icmp sgt i32 %27, 1023
  br i1 %49, label %50, label %59

50:                                               ; preds = %23
  %51 = fmul double %48, 0x7FE0000000000000
  %52 = add nsw i32 %27, -1023
  %53 = icmp ugt i32 %27, 2046
  %54 = fmul double %51, 0x7FE0000000000000
  %55 = tail call i32 @llvm.smin.i32(i32 %27, i32 3069)
  %56 = add nsw i32 %55, -2046
  %57 = select i1 %53, double %54, double %51
  %58 = select i1 %53, i32 %56, i32 %52
  br label %70

59:                                               ; preds = %23
  %60 = icmp slt i32 %27, -1022
  br i1 %60, label %61, label %70

61:                                               ; preds = %59
  %62 = fmul double %48, 0x360000000000000
  %63 = add nuw nsw i32 %27, 969
  %64 = icmp ult i32 %27, -1991
  %65 = fmul double %62, 0x360000000000000
  %66 = tail call i32 @llvm.smax.i32(i32 %27, i32 -2960)
  %67 = add nsw i32 %66, 1938
  %68 = select i1 %64, double %65, double %62
  %69 = select i1 %64, i32 %67, i32 %63
  br label %70

70:                                               ; preds = %61, %59, %50
  %71 = phi double [ %48, %59 ], [ %57, %50 ], [ %68, %61 ]
  %72 = phi i32 [ %27, %59 ], [ %58, %50 ], [ %69, %61 ]
  %73 = add nsw i32 %72, 1023
  %74 = zext nneg i32 %73 to i64
  %75 = shl nuw nsw i64 %74, 52
  %76 = bitcast i64 %75 to double
  %77 = fmul double %71, %76
  br label %78

78:                                               ; preds = %17, %21, %70
  %79 = phi double [ %22, %21 ], [ %77, %70 ], [ 0x7FF0000000000000, %17 ]
  %80 = fmul double %79, 5.000000e-01
  %81 = fdiv double 5.000000e-01, %79
  %82 = fadd double %80, %81
  br label %153

83:                                               ; preds = %15
  %84 = fmul double %4, 5.000000e-01
  %85 = fcmp ord double %84, 0.000000e+00
  br i1 %85, label %86, label %149

86:                                               ; preds = %83
  %87 = fcmp ogt double %84, 0x40862E42FEFA39EF
  br i1 %87, label %149, label %88

88:                                               ; preds = %86
  %89 = fcmp olt double %84, 0xC0874910D52D3051
  br i1 %89, label %149, label %90

90:                                               ; preds = %88
  %91 = fcmp olt double %84, 0x3C90000000000000
  br i1 %91, label %92, label %94

92:                                               ; preds = %90
  %93 = fadd double %84, 1.000000e+00
  br label %149

94:                                               ; preds = %90
  %95 = fmul double %84, 0x3FF71547652B82FE
  %96 = fadd double %95, 0x4338000000000000
  %97 = fadd double %96, 0xC338000000000000
  %98 = fptosi double %97 to i32
  %99 = fmul double %97, 0x3FE62E42FEE00000
  %100 = fsub double %84, %99
  %101 = fmul double %97, 0x3DEA39EF35793C76
  %102 = fsub double %100, %101
  %103 = fmul double %102, %102
  %104 = fmul double %103, 0x3E66376972BEA4D0
  %105 = fadd double %104, 0xBEBBBD41C5D26BF1
  %106 = fmul double %103, %105
  %107 = fadd double %106, 0x3F11566AAF25DE2C
  %108 = fmul double %103, %107
  %109 = fadd double %108, 0xBF66C16C16BEBD93
  %110 = fmul double %103, %109
  %111 = fadd double %110, 0x3FC555555555553E
  %112 = fmul double %103, %111
  %113 = fsub double %102, %112
  %114 = fmul double %102, %113
  %115 = fsub double 2.000000e+00, %113
  %116 = fdiv double %114, %115
  %117 = fsub double %101, %116
  %118 = fsub double %100, %117
  %119 = fadd double %118, 1.000000e+00
  %120 = icmp sgt i32 %98, 1023
  br i1 %120, label %121, label %130

121:                                              ; preds = %94
  %122 = fmul double %119, 0x7FE0000000000000
  %123 = add nsw i32 %98, -1023
  %124 = icmp ugt i32 %98, 2046
  %125 = fmul double %122, 0x7FE0000000000000
  %126 = tail call i32 @llvm.smin.i32(i32 %98, i32 3069)
  %127 = add nsw i32 %126, -2046
  %128 = select i1 %124, double %125, double %122
  %129 = select i1 %124, i32 %127, i32 %123
  br label %141

130:                                              ; preds = %94
  %131 = icmp slt i32 %98, -1022
  br i1 %131, label %132, label %141

132:                                              ; preds = %130
  %133 = fmul double %119, 0x360000000000000
  %134 = add nuw nsw i32 %98, 969
  %135 = icmp ult i32 %98, -1991
  %136 = fmul double %133, 0x360000000000000
  %137 = tail call i32 @llvm.smax.i32(i32 %98, i32 -2960)
  %138 = add nsw i32 %137, 1938
  %139 = select i1 %135, double %136, double %133
  %140 = select i1 %135, i32 %138, i32 %134
  br label %141

141:                                              ; preds = %132, %130, %121
  %142 = phi double [ %119, %130 ], [ %128, %121 ], [ %139, %132 ]
  %143 = phi i32 [ %98, %130 ], [ %129, %121 ], [ %140, %132 ]
  %144 = add nsw i32 %143, 1023
  %145 = zext nneg i32 %144 to i64
  %146 = shl nuw nsw i64 %145, 52
  %147 = bitcast i64 %146 to double
  %148 = fmul double %142, %147
  br label %149

149:                                              ; preds = %83, %86, %88, %92, %141
  %150 = phi double [ %93, %92 ], [ %148, %141 ], [ %84, %83 ], [ 0.000000e+00, %88 ], [ 0x7FF0000000000000, %86 ]
  %151 = fmul double %150, 5.000000e-01
  %152 = fmul double %150, %151
  br label %153

153:                                              ; preds = %8, %78, %149, %3, %1
  %154 = phi double [ %0, %1 ], [ %14, %8 ], [ %82, %78 ], [ %152, %149 ], [ 1.000000e+00, %3 ]
  ret double %154
}

define internal double @dovy_gpu_tanh(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %30

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = fcmp ogt double %4, 2.200000e+01
  br i1 %5, label %22, label %6

6:                                                ; preds = %3
  %7 = fcmp ult double %4, 5.500000e-01
  br i1 %7, label %14, label %8

8:                                                ; preds = %6
  %9 = fmul double %4, 2.000000e+00
  %10 = tail call double @dovy_gpu_expm1(double noundef %9)
  %11 = fadd double %10, 2.000000e+00
  %12 = fdiv double 2.000000e+00, %11
  %13 = fsub double 1.000000e+00, %12
  br label %22

14:                                               ; preds = %6
  %15 = fcmp ult double %4, 0x3E30000000000000
  br i1 %15, label %30, label %16

16:                                               ; preds = %14
  %17 = fmul double %4, -2.000000e+00
  %18 = tail call double @dovy_gpu_expm1(double noundef %17)
  %19 = fneg double %18
  %20 = fadd double %18, 2.000000e+00
  %21 = fdiv double %19, %20
  br label %22

22:                                               ; preds = %3, %8, %16
  %23 = phi double [ %13, %8 ], [ %21, %16 ], [ 1.000000e+00, %3 ]
  %24 = tail call double @llvm.fabs.f64(double %23)
  %25 = bitcast double %24 to i64
  %26 = bitcast double %0 to i64
  %27 = and i64 %26, -9223372036854775808
  %28 = or disjoint i64 %27, %25
  %29 = bitcast i64 %28 to double
  br label %30

30:                                               ; preds = %22, %14, %1
  %31 = phi double [ %0, %1 ], [ %29, %22 ], [ %0, %14 ]
  ret double %31
}

define internal double @dovy_gpu_asinh(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %262

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = fcmp oeq double %4, 0x7FF0000000000000
  %6 = fcmp olt double %4, 0x3E30000000000000
  %7 = or i1 %5, %6
  br i1 %7, label %262, label %8

8:                                                ; preds = %3
  %9 = fcmp ogt double %4, 0x41B0000000000000
  br i1 %9, label %10, label %123

10:                                               ; preds = %8
  %11 = bitcast double %4 to i64
  %12 = lshr i64 %11, 32
  %13 = trunc i64 %12 to i32
  %14 = fcmp oeq double %0, 0.000000e+00
  br i1 %14, label %120, label %15

15:                                               ; preds = %10
  %16 = icmp sgt i64 %11, -1
  br i1 %16, label %17, label %120

17:                                               ; preds = %15
  %18 = icmp ult i32 %13, 1048576
  %19 = fmul double %4, 0x4350000000000000
  %20 = bitcast double %19 to i64
  %21 = lshr i64 %20, 32
  %22 = trunc i64 %21 to i32
  %23 = select i1 %18, i32 %22, i32 %13
  %24 = select i1 %18, double %19, double %4
  %25 = lshr i32 %23, 20
  %26 = and i32 %23, 1048575
  %27 = add nuw nsw i32 %26, 614244
  %28 = and i32 %27, 1048576
  %29 = or disjoint i32 %28, %26
  %30 = xor i32 %29, 1072693248
  %31 = zext nneg i32 %30 to i64
  %32 = shl nuw nsw i64 %31, 32
  %33 = bitcast double %24 to i64
  %34 = and i64 %33, 4294967295
  %35 = or disjoint i64 %32, %34
  %36 = bitcast i64 %35 to double
  %37 = lshr i32 %27, 20
  %38 = select i1 %18, i32 -1077, i32 -1023
  %39 = add nsw i32 %25, %38
  %40 = add nsw i32 %39, %37
  %41 = fadd double %36, -1.000000e+00
  %42 = sitofp i32 %40 to double
  %43 = add i32 %23, 2
  %44 = and i32 %43, 1048575
  %45 = icmp ult i32 %44, 3
  br i1 %45, label %46, label %66

46:                                               ; preds = %17
  %47 = fcmp oeq double %41, 0.000000e+00
  br i1 %47, label %48, label %52

48:                                               ; preds = %46
  %49 = fmul double %42, 0x3FE62E42FEE00000
  %50 = fmul double %42, 0x3DEA39EF35793C76
  %51 = fadd double %49, %50
  br label %120

52:                                               ; preds = %46
  %53 = fmul double %41, %41
  %54 = fmul double %41, 0x3FD5555555555555
  %55 = fsub double 5.000000e-01, %54
  %56 = fmul double %53, %55
  %57 = icmp eq i32 %40, 0
  br i1 %57, label %58, label %60

58:                                               ; preds = %52
  %59 = fsub double %41, %56
  br label %120

60:                                               ; preds = %52
  %61 = fmul double %42, 0x3FE62E42FEE00000
  %62 = fmul double %42, 0x3DEA39EF35793C76
  %63 = fsub double %56, %62
  %64 = fsub double %63, %41
  %65 = fsub double %61, %64
  br label %120

66:                                               ; preds = %17
  %67 = fadd double %41, 2.000000e+00
  %68 = fdiv double %41, %67
  %69 = fmul double %68, %68
  %70 = add nsw i32 %26, -398458
  %71 = fmul double %69, %69
  %72 = sub nsw i32 440401, %26
  %73 = fmul double %71, 0x3FC39A09D078C69F
  %74 = fadd double %73, 0x3FCC71C51D8E78AF
  %75 = fmul double %71, %74
  %76 = fadd double %75, 0x3FD999999997FA04
  %77 = fmul double %71, %76
  %78 = fmul double %71, 0x3FC2F112DF3E5244
  %79 = fadd double %78, 0x3FC7466496CB03DE
  %80 = fmul double %71, %79
  %81 = fadd double %80, 0x3FD2492494229359
  %82 = fmul double %71, %81
  %83 = fadd double %82, 0x3FE5555555555593
  %84 = fmul double %69, %83
  %85 = or i32 %70, %72
  %86 = fadd double %77, %84
  %87 = icmp sgt i32 %85, 0
  br i1 %87, label %88, label %106

88:                                               ; preds = %66
  %89 = fmul double %41, 5.000000e-01
  %90 = fmul double %41, %89
  %91 = icmp eq i32 %40, 0
  br i1 %91, label %92, label %97

92:                                               ; preds = %88
  %93 = fadd double %90, %86
  %94 = fmul double %68, %93
  %95 = fsub double %94, %90
  %96 = fadd double %41, %95
  br label %120

97:                                               ; preds = %88
  %98 = fmul double %42, 0x3FE62E42FEE00000
  %99 = fadd double %90, %86
  %100 = fmul double %68, %99
  %101 = fmul double %42, 0x3DEA39EF35793C76
  %102 = fadd double %101, %100
  %103 = fsub double %90, %102
  %104 = fsub double %103, %41
  %105 = fsub double %98, %104
  br label %120

106:                                              ; preds = %66
  %107 = icmp eq i32 %40, 0
  br i1 %107, label %108, label %112

108:                                              ; preds = %106
  %109 = fsub double %41, %86
  %110 = fmul double %68, %109
  %111 = fsub double %41, %110
  br label %120

112:                                              ; preds = %106
  %113 = fmul double %42, 0x3FE62E42FEE00000
  %114 = fsub double %41, %86
  %115 = fmul double %68, %114
  %116 = fmul double %42, 0x3DEA39EF35793C76
  %117 = fsub double %115, %116
  %118 = fsub double %117, %41
  %119 = fsub double %113, %118
  br label %120

120:                                              ; preds = %10, %15, %48, %58, %60, %92, %97, %108, %112
  %121 = phi double [ %51, %48 ], [ %59, %58 ], [ %65, %60 ], [ %96, %92 ], [ %105, %97 ], [ %111, %108 ], [ %119, %112 ], [ 0xFFF0000000000000, %10 ], [ 0x7FF8000000000000, %15 ]
  %122 = fadd double %121, 0x3FE62E42FEFA39EF
  br label %254

123:                                              ; preds = %8
  %124 = fcmp ogt double %4, 2.000000e+00
  br i1 %124, label %125, label %246

125:                                              ; preds = %123
  %126 = fmul double %4, 2.000000e+00
  %127 = fmul double %0, %0
  %128 = fadd double %127, 1.000000e+00
  %129 = tail call double @llvm.sqrt.f64(double %128)
  %130 = fadd double %4, %129
  %131 = fdiv double 1.000000e+00, %130
  %132 = fadd double %126, %131
  %133 = bitcast double %132 to i64
  %134 = lshr i64 %133, 32
  %135 = trunc i64 %134 to i32
  %136 = fcmp ord double %132, 0.000000e+00
  br i1 %136, label %137, label %254

137:                                              ; preds = %125
  %138 = fcmp oeq double %132, 0.000000e+00
  br i1 %138, label %254, label %139

139:                                              ; preds = %137
  %140 = icmp sgt i64 %133, -1
  br i1 %140, label %141, label %254

141:                                              ; preds = %139
  %142 = fcmp oeq double %132, 0x7FF0000000000000
  br i1 %142, label %254, label %143

143:                                              ; preds = %141
  %144 = icmp ult i32 %135, 1048576
  %145 = fmul double %132, 0x4350000000000000
  %146 = bitcast double %145 to i64
  %147 = lshr i64 %146, 32
  %148 = trunc i64 %147 to i32
  %149 = select i1 %144, i32 %148, i32 %135
  %150 = select i1 %144, double %145, double %132
  %151 = lshr i32 %149, 20
  %152 = and i32 %149, 1048575
  %153 = add nuw nsw i32 %152, 614244
  %154 = and i32 %153, 1048576
  %155 = or disjoint i32 %154, %152
  %156 = xor i32 %155, 1072693248
  %157 = zext nneg i32 %156 to i64
  %158 = shl nuw nsw i64 %157, 32
  %159 = bitcast double %150 to i64
  %160 = and i64 %159, 4294967295
  %161 = or disjoint i64 %158, %160
  %162 = bitcast i64 %161 to double
  %163 = lshr i32 %153, 20
  %164 = select i1 %144, i32 -1077, i32 -1023
  %165 = add nsw i32 %151, %164
  %166 = add nsw i32 %165, %163
  %167 = fadd double %162, -1.000000e+00
  %168 = sitofp i32 %166 to double
  %169 = add i32 %149, 2
  %170 = and i32 %169, 1048575
  %171 = icmp ult i32 %170, 3
  br i1 %171, label %172, label %192

172:                                              ; preds = %143
  %173 = fcmp oeq double %167, 0.000000e+00
  br i1 %173, label %174, label %178

174:                                              ; preds = %172
  %175 = fmul double %168, 0x3FE62E42FEE00000
  %176 = fmul double %168, 0x3DEA39EF35793C76
  %177 = fadd double %175, %176
  br label %254

178:                                              ; preds = %172
  %179 = fmul double %167, %167
  %180 = fmul double %167, 0x3FD5555555555555
  %181 = fsub double 5.000000e-01, %180
  %182 = fmul double %179, %181
  %183 = icmp eq i32 %166, 0
  br i1 %183, label %184, label %186

184:                                              ; preds = %178
  %185 = fsub double %167, %182
  br label %254

186:                                              ; preds = %178
  %187 = fmul double %168, 0x3FE62E42FEE00000
  %188 = fmul double %168, 0x3DEA39EF35793C76
  %189 = fsub double %182, %188
  %190 = fsub double %189, %167
  %191 = fsub double %187, %190
  br label %254

192:                                              ; preds = %143
  %193 = fadd double %167, 2.000000e+00
  %194 = fdiv double %167, %193
  %195 = fmul double %194, %194
  %196 = add nsw i32 %152, -398458
  %197 = fmul double %195, %195
  %198 = sub nsw i32 440401, %152
  %199 = fmul double %197, 0x3FC39A09D078C69F
  %200 = fadd double %199, 0x3FCC71C51D8E78AF
  %201 = fmul double %197, %200
  %202 = fadd double %201, 0x3FD999999997FA04
  %203 = fmul double %197, %202
  %204 = fmul double %197, 0x3FC2F112DF3E5244
  %205 = fadd double %204, 0x3FC7466496CB03DE
  %206 = fmul double %197, %205
  %207 = fadd double %206, 0x3FD2492494229359
  %208 = fmul double %197, %207
  %209 = fadd double %208, 0x3FE5555555555593
  %210 = fmul double %195, %209
  %211 = or i32 %196, %198
  %212 = fadd double %203, %210
  %213 = icmp sgt i32 %211, 0
  br i1 %213, label %214, label %232

214:                                              ; preds = %192
  %215 = fmul double %167, 5.000000e-01
  %216 = fmul double %167, %215
  %217 = icmp eq i32 %166, 0
  br i1 %217, label %218, label %223

218:                                              ; preds = %214
  %219 = fadd double %216, %212
  %220 = fmul double %194, %219
  %221 = fsub double %220, %216
  %222 = fadd double %167, %221
  br label %254

223:                                              ; preds = %214
  %224 = fmul double %168, 0x3FE62E42FEE00000
  %225 = fadd double %216, %212
  %226 = fmul double %194, %225
  %227 = fmul double %168, 0x3DEA39EF35793C76
  %228 = fadd double %227, %226
  %229 = fsub double %216, %228
  %230 = fsub double %229, %167
  %231 = fsub double %224, %230
  br label %254

232:                                              ; preds = %192
  %233 = icmp eq i32 %166, 0
  br i1 %233, label %234, label %238

234:                                              ; preds = %232
  %235 = fsub double %167, %212
  %236 = fmul double %194, %235
  %237 = fsub double %167, %236
  br label %254

238:                                              ; preds = %232
  %239 = fmul double %168, 0x3FE62E42FEE00000
  %240 = fsub double %167, %212
  %241 = fmul double %194, %240
  %242 = fmul double %168, 0x3DEA39EF35793C76
  %243 = fsub double %241, %242
  %244 = fsub double %243, %167
  %245 = fsub double %239, %244
  br label %254

246:                                              ; preds = %123
  %247 = fmul double %0, %0
  %248 = fadd double %247, 1.000000e+00
  %249 = tail call double @llvm.sqrt.f64(double %248)
  %250 = fadd double %249, 1.000000e+00
  %251 = fdiv double %247, %250
  %252 = fadd double %4, %251
  %253 = tail call double @dovy_gpu_log1p(double noundef %252)
  br label %254

254:                                              ; preds = %238, %234, %223, %218, %186, %184, %174, %141, %139, %137, %125, %246, %120
  %255 = phi double [ %122, %120 ], [ %253, %246 ], [ %132, %125 ], [ 0x7FF0000000000000, %141 ], [ %177, %174 ], [ %185, %184 ], [ %191, %186 ], [ %222, %218 ], [ %231, %223 ], [ %237, %234 ], [ %245, %238 ], [ 0xFFF0000000000000, %137 ], [ 0x7FF8000000000000, %139 ]
  %256 = tail call double @llvm.fabs.f64(double %255)
  %257 = bitcast double %256 to i64
  %258 = bitcast double %0 to i64
  %259 = and i64 %258, -9223372036854775808
  %260 = or disjoint i64 %259, %257
  %261 = bitcast i64 %260 to double
  br label %262

262:                                              ; preds = %254, %1, %3
  %263 = phi double [ %0, %3 ], [ %0, %1 ], [ %261, %254 ]
  ret double %263
}

define internal double @dovy_gpu_acosh(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %253

3:                                                ; preds = %1
  %4 = fcmp olt double %0, 1.000000e+00
  br i1 %4, label %253, label %5

5:                                                ; preds = %3
  %6 = fcmp oeq double %0, 0x7FF0000000000000
  br i1 %6, label %253, label %7

7:                                                ; preds = %5
  %8 = fcmp ogt double %0, 0x41B0000000000000
  br i1 %8, label %9, label %122

9:                                                ; preds = %7
  %10 = bitcast double %0 to i64
  %11 = lshr i64 %10, 32
  %12 = trunc i64 %11 to i32
  %13 = fcmp oeq double %0, 0.000000e+00
  br i1 %13, label %119, label %14

14:                                               ; preds = %9
  %15 = icmp sgt i64 %10, -1
  br i1 %15, label %16, label %119

16:                                               ; preds = %14
  %17 = icmp ult i32 %12, 1048576
  %18 = fmul double %0, 0x4350000000000000
  %19 = bitcast double %18 to i64
  %20 = lshr i64 %19, 32
  %21 = trunc i64 %20 to i32
  %22 = select i1 %17, i32 %21, i32 %12
  %23 = select i1 %17, double %18, double %0
  %24 = lshr i32 %22, 20
  %25 = and i32 %22, 1048575
  %26 = add nuw nsw i32 %25, 614244
  %27 = and i32 %26, 1048576
  %28 = or disjoint i32 %27, %25
  %29 = xor i32 %28, 1072693248
  %30 = zext nneg i32 %29 to i64
  %31 = shl nuw nsw i64 %30, 32
  %32 = bitcast double %23 to i64
  %33 = and i64 %32, 4294967295
  %34 = or disjoint i64 %31, %33
  %35 = bitcast i64 %34 to double
  %36 = lshr i32 %26, 20
  %37 = select i1 %17, i32 -1077, i32 -1023
  %38 = add nsw i32 %24, %37
  %39 = add nsw i32 %38, %36
  %40 = fadd double %35, -1.000000e+00
  %41 = sitofp i32 %39 to double
  %42 = add i32 %22, 2
  %43 = and i32 %42, 1048575
  %44 = icmp ult i32 %43, 3
  br i1 %44, label %45, label %65

45:                                               ; preds = %16
  %46 = fcmp oeq double %40, 0.000000e+00
  br i1 %46, label %47, label %51

47:                                               ; preds = %45
  %48 = fmul double %41, 0x3FE62E42FEE00000
  %49 = fmul double %41, 0x3DEA39EF35793C76
  %50 = fadd double %48, %49
  br label %119

51:                                               ; preds = %45
  %52 = fmul double %40, %40
  %53 = fmul double %40, 0x3FD5555555555555
  %54 = fsub double 5.000000e-01, %53
  %55 = fmul double %52, %54
  %56 = icmp eq i32 %39, 0
  br i1 %56, label %57, label %59

57:                                               ; preds = %51
  %58 = fsub double %40, %55
  br label %119

59:                                               ; preds = %51
  %60 = fmul double %41, 0x3FE62E42FEE00000
  %61 = fmul double %41, 0x3DEA39EF35793C76
  %62 = fsub double %55, %61
  %63 = fsub double %62, %40
  %64 = fsub double %60, %63
  br label %119

65:                                               ; preds = %16
  %66 = fadd double %40, 2.000000e+00
  %67 = fdiv double %40, %66
  %68 = fmul double %67, %67
  %69 = add nsw i32 %25, -398458
  %70 = fmul double %68, %68
  %71 = sub nsw i32 440401, %25
  %72 = fmul double %70, 0x3FC39A09D078C69F
  %73 = fadd double %72, 0x3FCC71C51D8E78AF
  %74 = fmul double %70, %73
  %75 = fadd double %74, 0x3FD999999997FA04
  %76 = fmul double %70, %75
  %77 = fmul double %70, 0x3FC2F112DF3E5244
  %78 = fadd double %77, 0x3FC7466496CB03DE
  %79 = fmul double %70, %78
  %80 = fadd double %79, 0x3FD2492494229359
  %81 = fmul double %70, %80
  %82 = fadd double %81, 0x3FE5555555555593
  %83 = fmul double %68, %82
  %84 = or i32 %69, %71
  %85 = fadd double %76, %83
  %86 = icmp sgt i32 %84, 0
  br i1 %86, label %87, label %105

87:                                               ; preds = %65
  %88 = fmul double %40, 5.000000e-01
  %89 = fmul double %40, %88
  %90 = icmp eq i32 %39, 0
  br i1 %90, label %91, label %96

91:                                               ; preds = %87
  %92 = fadd double %89, %85
  %93 = fmul double %67, %92
  %94 = fsub double %93, %89
  %95 = fadd double %40, %94
  br label %119

96:                                               ; preds = %87
  %97 = fmul double %41, 0x3FE62E42FEE00000
  %98 = fadd double %89, %85
  %99 = fmul double %67, %98
  %100 = fmul double %41, 0x3DEA39EF35793C76
  %101 = fadd double %100, %99
  %102 = fsub double %89, %101
  %103 = fsub double %102, %40
  %104 = fsub double %97, %103
  br label %119

105:                                              ; preds = %65
  %106 = icmp eq i32 %39, 0
  br i1 %106, label %107, label %111

107:                                              ; preds = %105
  %108 = fsub double %40, %85
  %109 = fmul double %67, %108
  %110 = fsub double %40, %109
  br label %119

111:                                              ; preds = %105
  %112 = fmul double %41, 0x3FE62E42FEE00000
  %113 = fsub double %40, %85
  %114 = fmul double %67, %113
  %115 = fmul double %41, 0x3DEA39EF35793C76
  %116 = fsub double %114, %115
  %117 = fsub double %116, %40
  %118 = fsub double %112, %117
  br label %119

119:                                              ; preds = %9, %14, %47, %57, %59, %91, %96, %107, %111
  %120 = phi double [ %50, %47 ], [ %58, %57 ], [ %64, %59 ], [ %95, %91 ], [ %104, %96 ], [ %110, %107 ], [ %118, %111 ], [ 0xFFF0000000000000, %9 ], [ 0x7FF8000000000000, %14 ]
  %121 = fadd double %120, 0x3FE62E42FEFA39EF
  br label %253

122:                                              ; preds = %7
  %123 = fcmp ogt double %0, 2.000000e+00
  br i1 %123, label %124, label %245

124:                                              ; preds = %122
  %125 = fmul double %0, 2.000000e+00
  %126 = fmul double %0, %0
  %127 = fadd double %126, -1.000000e+00
  %128 = tail call double @llvm.sqrt.f64(double %127)
  %129 = fadd double %128, %0
  %130 = fdiv double 1.000000e+00, %129
  %131 = fsub double %125, %130
  %132 = bitcast double %131 to i64
  %133 = lshr i64 %132, 32
  %134 = trunc i64 %133 to i32
  %135 = fcmp ord double %131, 0.000000e+00
  br i1 %135, label %136, label %253

136:                                              ; preds = %124
  %137 = fcmp oeq double %131, 0.000000e+00
  br i1 %137, label %253, label %138

138:                                              ; preds = %136
  %139 = icmp sgt i64 %132, -1
  br i1 %139, label %140, label %253

140:                                              ; preds = %138
  %141 = fcmp oeq double %131, 0x7FF0000000000000
  br i1 %141, label %253, label %142

142:                                              ; preds = %140
  %143 = icmp ult i32 %134, 1048576
  %144 = fmul double %131, 0x4350000000000000
  %145 = bitcast double %144 to i64
  %146 = lshr i64 %145, 32
  %147 = trunc i64 %146 to i32
  %148 = select i1 %143, i32 %147, i32 %134
  %149 = select i1 %143, double %144, double %131
  %150 = lshr i32 %148, 20
  %151 = and i32 %148, 1048575
  %152 = add nuw nsw i32 %151, 614244
  %153 = and i32 %152, 1048576
  %154 = or disjoint i32 %153, %151
  %155 = xor i32 %154, 1072693248
  %156 = zext nneg i32 %155 to i64
  %157 = shl nuw nsw i64 %156, 32
  %158 = bitcast double %149 to i64
  %159 = and i64 %158, 4294967295
  %160 = or disjoint i64 %157, %159
  %161 = bitcast i64 %160 to double
  %162 = lshr i32 %152, 20
  %163 = select i1 %143, i32 -1077, i32 -1023
  %164 = add nsw i32 %150, %163
  %165 = add nsw i32 %164, %162
  %166 = fadd double %161, -1.000000e+00
  %167 = sitofp i32 %165 to double
  %168 = add i32 %148, 2
  %169 = and i32 %168, 1048575
  %170 = icmp ult i32 %169, 3
  br i1 %170, label %171, label %191

171:                                              ; preds = %142
  %172 = fcmp oeq double %166, 0.000000e+00
  br i1 %172, label %173, label %177

173:                                              ; preds = %171
  %174 = fmul double %167, 0x3FE62E42FEE00000
  %175 = fmul double %167, 0x3DEA39EF35793C76
  %176 = fadd double %174, %175
  br label %253

177:                                              ; preds = %171
  %178 = fmul double %166, %166
  %179 = fmul double %166, 0x3FD5555555555555
  %180 = fsub double 5.000000e-01, %179
  %181 = fmul double %178, %180
  %182 = icmp eq i32 %165, 0
  br i1 %182, label %183, label %185

183:                                              ; preds = %177
  %184 = fsub double %166, %181
  br label %253

185:                                              ; preds = %177
  %186 = fmul double %167, 0x3FE62E42FEE00000
  %187 = fmul double %167, 0x3DEA39EF35793C76
  %188 = fsub double %181, %187
  %189 = fsub double %188, %166
  %190 = fsub double %186, %189
  br label %253

191:                                              ; preds = %142
  %192 = fadd double %166, 2.000000e+00
  %193 = fdiv double %166, %192
  %194 = fmul double %193, %193
  %195 = add nsw i32 %151, -398458
  %196 = fmul double %194, %194
  %197 = sub nsw i32 440401, %151
  %198 = fmul double %196, 0x3FC39A09D078C69F
  %199 = fadd double %198, 0x3FCC71C51D8E78AF
  %200 = fmul double %196, %199
  %201 = fadd double %200, 0x3FD999999997FA04
  %202 = fmul double %196, %201
  %203 = fmul double %196, 0x3FC2F112DF3E5244
  %204 = fadd double %203, 0x3FC7466496CB03DE
  %205 = fmul double %196, %204
  %206 = fadd double %205, 0x3FD2492494229359
  %207 = fmul double %196, %206
  %208 = fadd double %207, 0x3FE5555555555593
  %209 = fmul double %194, %208
  %210 = or i32 %195, %197
  %211 = fadd double %202, %209
  %212 = icmp sgt i32 %210, 0
  br i1 %212, label %213, label %231

213:                                              ; preds = %191
  %214 = fmul double %166, 5.000000e-01
  %215 = fmul double %166, %214
  %216 = icmp eq i32 %165, 0
  br i1 %216, label %217, label %222

217:                                              ; preds = %213
  %218 = fadd double %215, %211
  %219 = fmul double %193, %218
  %220 = fsub double %219, %215
  %221 = fadd double %166, %220
  br label %253

222:                                              ; preds = %213
  %223 = fmul double %167, 0x3FE62E42FEE00000
  %224 = fadd double %215, %211
  %225 = fmul double %193, %224
  %226 = fmul double %167, 0x3DEA39EF35793C76
  %227 = fadd double %226, %225
  %228 = fsub double %215, %227
  %229 = fsub double %228, %166
  %230 = fsub double %223, %229
  br label %253

231:                                              ; preds = %191
  %232 = icmp eq i32 %165, 0
  br i1 %232, label %233, label %237

233:                                              ; preds = %231
  %234 = fsub double %166, %211
  %235 = fmul double %193, %234
  %236 = fsub double %166, %235
  br label %253

237:                                              ; preds = %231
  %238 = fmul double %167, 0x3FE62E42FEE00000
  %239 = fsub double %166, %211
  %240 = fmul double %193, %239
  %241 = fmul double %167, 0x3DEA39EF35793C76
  %242 = fsub double %240, %241
  %243 = fsub double %242, %166
  %244 = fsub double %238, %243
  br label %253

245:                                              ; preds = %122
  %246 = fadd double %0, -1.000000e+00
  %247 = fmul double %246, 2.000000e+00
  %248 = fmul double %246, %246
  %249 = fadd double %247, %248
  %250 = tail call double @llvm.sqrt.f64(double %249)
  %251 = fadd double %246, %250
  %252 = tail call double @dovy_gpu_log1p(double noundef %251)
  br label %253

253:                                              ; preds = %237, %233, %222, %217, %185, %183, %173, %140, %138, %136, %124, %3, %5, %1, %245, %119
  %254 = phi double [ %121, %119 ], [ %252, %245 ], [ %0, %1 ], [ 0x7FF0000000000000, %5 ], [ 0x7FF8000000000000, %3 ], [ %131, %124 ], [ 0x7FF0000000000000, %140 ], [ %176, %173 ], [ %184, %183 ], [ %190, %185 ], [ %221, %217 ], [ %230, %222 ], [ %236, %233 ], [ %244, %237 ], [ 0xFFF0000000000000, %136 ], [ 0x7FF8000000000000, %138 ]
  ret double %254
}

define internal double @dovy_gpu_atanh(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %36

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = fcmp ogt double %4, 1.000000e+00
  br i1 %5, label %36, label %6

6:                                                ; preds = %3
  %7 = fcmp oeq double %4, 1.000000e+00
  br i1 %7, label %8, label %13

8:                                                ; preds = %6
  %9 = bitcast double %0 to i64
  %10 = and i64 %9, -9223372036854775808
  %11 = or disjoint i64 %10, 9218868437227405312
  %12 = bitcast i64 %11 to double
  br label %36

13:                                               ; preds = %6
  %14 = fcmp olt double %4, 0x3E30000000000000
  br i1 %14, label %36, label %15

15:                                               ; preds = %13
  %16 = fcmp olt double %4, 5.000000e-01
  %17 = fadd double %4, %4
  br i1 %16, label %18, label %23

18:                                               ; preds = %15
  %19 = fmul double %4, %17
  %20 = fsub double 1.000000e+00, %4
  %21 = fdiv double %19, %20
  %22 = fadd double %17, %21
  br label %26

23:                                               ; preds = %15
  %24 = fsub double 1.000000e+00, %4
  %25 = fdiv double %17, %24
  br label %26

26:                                               ; preds = %23, %18
  %27 = phi double [ %25, %23 ], [ %22, %18 ]
  %28 = tail call double @dovy_gpu_log1p(double noundef %27)
  %29 = fmul double %28, 5.000000e-01
  %30 = tail call double @llvm.fabs.f64(double %29)
  %31 = bitcast double %30 to i64
  %32 = bitcast double %0 to i64
  %33 = and i64 %32, -9223372036854775808
  %34 = or disjoint i64 %33, %31
  %35 = bitcast i64 %34 to double
  br label %36

36:                                               ; preds = %3, %8, %26, %13, %1
  %37 = phi double [ %0, %1 ], [ %12, %8 ], [ %35, %26 ], [ %0, %13 ], [ 0x7FF8000000000000, %3 ]
  ret double %37
}

define internal double @dovy_gpu_cbrt(double noundef %0) {
  %2 = fcmp ueq double %0, 0.000000e+00
  br i1 %2, label %46, label %3

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = fcmp oeq double %4, 0x7FF0000000000000
  br i1 %5, label %46, label %6

6:                                                ; preds = %3
  %7 = fcmp olt double %4, 0x170000000000000
  %8 = fmul double %4, 0x52B0000000000000
  %9 = select i1 %7, double %8, double %4
  %10 = bitcast double %9 to i64
  %11 = lshr i64 %10, 32
  %12 = trunc i64 %11 to i32
  %13 = udiv i32 %12, 3
  %14 = add nuw nsw i32 %13, 715094163
  %15 = zext nneg i32 %14 to i64
  %16 = shl nuw nsw i64 %15, 32
  %17 = bitcast i64 %16 to double
  br label %34

18:                                               ; preds = %34
  %19 = select i1 %7, double 0x39B0000000000000, double 1.000000e+00
  %20 = fmul double %43, %43
  %21 = fmul double %43, %20
  %22 = fsub double %21, %9
  %23 = fmul double %43, 3.000000e+00
  %24 = fmul double %43, %23
  %25 = fdiv double %22, %24
  %26 = fsub double %43, %25
  %27 = fmul double %19, %26
  %28 = tail call double @llvm.fabs.f64(double %27)
  %29 = bitcast double %28 to i64
  %30 = bitcast double %0 to i64
  %31 = and i64 %30, -9223372036854775808
  %32 = or disjoint i64 %31, %29
  %33 = bitcast i64 %32 to double
  br label %46

34:                                               ; preds = %6, %34
  %35 = phi i32 [ 0, %6 ], [ %44, %34 ]
  %36 = phi double [ %17, %6 ], [ %43, %34 ]
  %37 = fmul double %36, %36
  %38 = fmul double %36, %37
  %39 = fsub double %38, %9
  %40 = fmul double %36, 3.000000e+00
  %41 = fmul double %36, %40
  %42 = fdiv double %39, %41
  %43 = fsub double %36, %42
  %44 = add nuw nsw i32 %35, 1
  %45 = icmp eq i32 %44, 5
  br i1 %45, label %18, label %34

46:                                               ; preds = %1, %3, %18
  %47 = phi double [ %33, %18 ], [ %0, %3 ], [ %0, %1 ]
  ret double %47
}

define internal double @dovy_gpu_hypot(double noundef %0, double noundef %1) {
  %3 = tail call noundef double @llvm.fabs.f64(double %0)
  %4 = tail call noundef double @llvm.fabs.f64(double %1)
  %5 = fcmp oeq double %3, 0x7FF0000000000000
  %6 = fcmp oeq double %4, 0x7FF0000000000000
  %7 = or i1 %5, %6
  br i1 %7, label %37, label %8

8:                                                ; preds = %2
  %9 = fcmp ord double %0, %1
  br i1 %9, label %12, label %10

10:                                               ; preds = %8
  %11 = fadd double %3, %4
  br label %37

12:                                               ; preds = %8
  %13 = fcmp olt double %3, %4
  %14 = select i1 %13, double %3, double %4
  %15 = select i1 %13, double %4, double %3
  %16 = fcmp oeq double %14, 0.000000e+00
  br i1 %16, label %37, label %17

17:                                               ; preds = %12
  %18 = fcmp ogt double %15, 0x5F30000000000000
  br i1 %18, label %19, label %22

19:                                               ; preds = %17
  %20 = fmul double %15, 0x1A70000000000000
  %21 = fmul double %14, 0x1A70000000000000
  br label %27

22:                                               ; preds = %17
  %23 = fcmp olt double %14, 0x20B0000000000000
  br i1 %23, label %24, label %27

24:                                               ; preds = %22
  %25 = fmul double %14, 0x6570000000000000
  %26 = fmul double %15, 0x6570000000000000
  br label %27

27:                                               ; preds = %22, %24, %19
  %28 = phi double [ %21, %19 ], [ %25, %24 ], [ %14, %22 ]
  %29 = phi double [ %20, %19 ], [ %26, %24 ], [ %15, %22 ]
  %30 = phi double [ 0x6570000000000000, %19 ], [ 0x1A70000000000000, %24 ], [ 1.000000e+00, %22 ]
  %31 = fdiv double %28, %29
  %32 = fmul double %31, %31
  %33 = fadd double %32, 1.000000e+00
  %34 = tail call double @llvm.sqrt.f64(double %33)
  %35 = fmul double %29, %34
  %36 = fmul double %30, %35
  br label %37

37:                                               ; preds = %12, %2, %27, %10
  %38 = phi double [ %11, %10 ], [ %36, %27 ], [ 0x7FF0000000000000, %2 ], [ %15, %12 ]
  ret double %38
}

define internal double @dovy_gpu_erf(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %86

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = fcmp olt double %4, 8.437500e-01
  br i1 %5, label %6, label %37

6:                                                ; preds = %3
  %7 = fcmp olt double %4, 0x3E30000000000000
  br i1 %7, label %8, label %11

8:                                                ; preds = %6
  %9 = fmul double %0, 0x3FC06EBA8214DB69
  %10 = fadd double %9, %0
  br label %86

11:                                               ; preds = %6
  %12 = fmul double %0, %0
  br label %13

13:                                               ; preds = %13, %11
  %14 = phi i32 [ %21, %13 ], [ 3, %11 ]
  %15 = phi double [ %20, %13 ], [ 0xBEF8EAD6120016AC, %11 ]
  %16 = fmul double %12, %15
  %17 = zext nneg i32 %14 to i64
  %18 = getelementptr inbounds double, ptr @pp, i64 %17
  %19 = load double, ptr %18, align 8
  %20 = fadd double %16, %19
  %21 = add nsw i32 %14, -1
  %22 = icmp eq i32 %14, 0
  br i1 %22, label %23, label %13

23:                                               ; preds = %13, %23
  %24 = phi i32 [ %31, %23 ], [ 4, %13 ]
  %25 = phi double [ %30, %23 ], [ 0xBED09C4342A26120, %13 ]
  %26 = fmul double %12, %25
  %27 = zext nneg i32 %24 to i64
  %28 = getelementptr inbounds double, ptr @qq, i64 %27
  %29 = load double, ptr %28, align 8
  %30 = fadd double %26, %29
  %31 = add nsw i32 %24, -1
  %32 = icmp eq i32 %24, 0
  br i1 %32, label %33, label %23

33:                                               ; preds = %23
  %34 = fdiv double %20, %30
  %35 = fmul double %34, %0
  %36 = fadd double %35, %0
  br label %86

37:                                               ; preds = %3
  %38 = fcmp olt double %4, 1.250000e+00
  br i1 %38, label %39, label %70

39:                                               ; preds = %37
  %40 = fadd double %4, -1.000000e+00
  br label %41

41:                                               ; preds = %41, %39
  %42 = phi i32 [ %49, %41 ], [ 5, %39 ]
  %43 = phi double [ %48, %41 ], [ 0xBF61BF380A96073F, %39 ]
  %44 = fmul double %40, %43
  %45 = zext nneg i32 %42 to i64
  %46 = getelementptr inbounds double, ptr @pa, i64 %45
  %47 = load double, ptr %46, align 8
  %48 = fadd double %44, %47
  %49 = add nsw i32 %42, -1
  %50 = icmp eq i32 %42, 0
  br i1 %50, label %51, label %41

51:                                               ; preds = %41, %51
  %52 = phi i32 [ %59, %51 ], [ 5, %41 ]
  %53 = phi double [ %58, %51 ], [ 0x3F888B545735151D, %41 ]
  %54 = fmul double %40, %53
  %55 = zext nneg i32 %52 to i64
  %56 = getelementptr inbounds double, ptr @qa, i64 %55
  %57 = load double, ptr %56, align 8
  %58 = fadd double %54, %57
  %59 = add nsw i32 %52, -1
  %60 = icmp eq i32 %52, 0
  br i1 %60, label %61, label %51

61:                                               ; preds = %51
  %62 = fdiv double %48, %58
  %63 = fadd double %62, 0x3FEB0AC160000000
  %64 = tail call double @llvm.fabs.f64(double %63)
  %65 = bitcast double %64 to i64
  %66 = bitcast double %0 to i64
  %67 = and i64 %66, -9223372036854775808
  %68 = or disjoint i64 %67, %65
  %69 = bitcast i64 %68 to double
  br label %86

70:                                               ; preds = %37
  %71 = fcmp ult double %4, 6.000000e+00
  br i1 %71, label %77, label %72

72:                                               ; preds = %70
  %73 = bitcast double %0 to i64
  %74 = and i64 %73, -9223372036854775808
  %75 = or disjoint i64 %74, 4607182418800017408
  %76 = bitcast i64 %75 to double
  br label %86

77:                                               ; preds = %70
  %78 = tail call fastcc double @erfc_tail(double noundef %4)
  %79 = fsub double 1.000000e+00, %78
  %80 = tail call double @llvm.fabs.f64(double %79)
  %81 = bitcast double %80 to i64
  %82 = bitcast double %0 to i64
  %83 = and i64 %82, -9223372036854775808
  %84 = or disjoint i64 %83, %81
  %85 = bitcast i64 %84 to double
  br label %86

86:                                               ; preds = %8, %33, %61, %72, %77, %1
  %87 = phi double [ %0, %1 ], [ %10, %8 ], [ %36, %33 ], [ %69, %61 ], [ %76, %72 ], [ %85, %77 ]
  ret double %87
}

define internal fastcc double @erfc_tail(double noundef %0) unnamed_addr {
  %2 = fmul double %0, %0
  %3 = fdiv double 1.000000e+00, %2
  %4 = fcmp olt double %0, 0x4006DB6DB6DB6DB7
  br i1 %4, label %5, label %25

5:                                                ; preds = %1, %5
  %6 = phi i32 [ %13, %5 ], [ 6, %1 ]
  %7 = phi double [ %12, %5 ], [ 0xC023A0EFC69AC25C, %1 ]
  %8 = fmul double %3, %7
  %9 = zext nneg i32 %6 to i64
  %10 = getelementptr inbounds double, ptr @ra, i64 %9
  %11 = load double, ptr %10, align 8
  %12 = fadd double %8, %11
  %13 = add nsw i32 %6, -1
  %14 = icmp eq i32 %6, 0
  br i1 %14, label %15, label %5

15:                                               ; preds = %5, %15
  %16 = phi i32 [ %23, %15 ], [ 7, %5 ]
  %17 = phi double [ %22, %15 ], [ 0xBFAEEFF2EE749A62, %5 ]
  %18 = fmul double %3, %17
  %19 = zext nneg i32 %16 to i64
  %20 = getelementptr inbounds double, ptr @sa, i64 %19
  %21 = load double, ptr %20, align 8
  %22 = fadd double %18, %21
  %23 = add nsw i32 %16, -1
  %24 = icmp eq i32 %16, 0
  br i1 %24, label %45, label %15

25:                                               ; preds = %1, %25
  %26 = phi i32 [ %33, %25 ], [ 5, %1 ]
  %27 = phi double [ %32, %25 ], [ 0xC07E384E9BDC383F, %1 ]
  %28 = fmul double %3, %27
  %29 = zext nneg i32 %26 to i64
  %30 = getelementptr inbounds double, ptr @rb, i64 %29
  %31 = load double, ptr %30, align 8
  %32 = fadd double %28, %31
  %33 = add nsw i32 %26, -1
  %34 = icmp eq i32 %26, 0
  br i1 %34, label %35, label %25

35:                                               ; preds = %25, %35
  %36 = phi i32 [ %43, %35 ], [ 6, %25 ]
  %37 = phi double [ %42, %35 ], [ 0xC03670E242712D62, %25 ]
  %38 = fmul double %3, %37
  %39 = zext nneg i32 %36 to i64
  %40 = getelementptr inbounds double, ptr @sb, i64 %39
  %41 = load double, ptr %40, align 8
  %42 = fadd double %38, %41
  %43 = add nsw i32 %36, -1
  %44 = icmp eq i32 %36, 0
  br i1 %44, label %45, label %35

45:                                               ; preds = %35, %15
  %46 = phi double [ %22, %15 ], [ %42, %35 ]
  %47 = phi double [ %12, %15 ], [ %32, %35 ]
  %48 = bitcast double %0 to i64
  %49 = and i64 %48, -4294967296
  %50 = bitcast i64 %49 to double
  %51 = fmul double %50, %50
  %52 = fsub double -5.625000e-01, %51
  %53 = fcmp ord double %52, 0.000000e+00
  br i1 %53, label %54, label %118

54:                                               ; preds = %45
  %55 = fcmp ogt double %52, 0x40862E42FEFA39EF
  br i1 %55, label %118, label %56

56:                                               ; preds = %54
  %57 = fcmp olt double %52, 0xC0874910D52D3051
  br i1 %57, label %118, label %58

58:                                               ; preds = %56
  %59 = tail call noundef double @llvm.fabs.f64(double %52)
  %60 = fcmp olt double %59, 0x3C90000000000000
  br i1 %60, label %61, label %63

61:                                               ; preds = %58
  %62 = fadd double %52, 1.000000e+00
  br label %118

63:                                               ; preds = %58
  %64 = fmul double %52, 0x3FF71547652B82FE
  %65 = fadd double %64, 0x4338000000000000
  %66 = fadd double %65, 0xC338000000000000
  %67 = fptosi double %66 to i32
  %68 = fmul double %66, 0x3FE62E42FEE00000
  %69 = fsub double %52, %68
  %70 = fmul double %66, 0x3DEA39EF35793C76
  %71 = fsub double %69, %70
  %72 = fmul double %71, %71
  %73 = fmul double %72, 0x3E66376972BEA4D0
  %74 = fadd double %73, 0xBEBBBD41C5D26BF1
  %75 = fmul double %72, %74
  %76 = fadd double %75, 0x3F11566AAF25DE2C
  %77 = fmul double %72, %76
  %78 = fadd double %77, 0xBF66C16C16BEBD93
  %79 = fmul double %72, %78
  %80 = fadd double %79, 0x3FC555555555553E
  %81 = fmul double %72, %80
  %82 = fsub double %71, %81
  %83 = fmul double %71, %82
  %84 = fsub double 2.000000e+00, %82
  %85 = fdiv double %83, %84
  %86 = fsub double %85, %70
  %87 = fadd double %69, %86
  %88 = fadd double %87, 1.000000e+00
  %89 = icmp sgt i32 %67, 1023
  br i1 %89, label %90, label %99

90:                                               ; preds = %63
  %91 = fmul double %88, 0x7FE0000000000000
  %92 = add nsw i32 %67, -1023
  %93 = icmp ugt i32 %67, 2046
  %94 = fmul double %91, 0x7FE0000000000000
  %95 = tail call i32 @llvm.smin.i32(i32 %67, i32 3069)
  %96 = add nsw i32 %95, -2046
  %97 = select i1 %93, double %94, double %91
  %98 = select i1 %93, i32 %96, i32 %92
  br label %110

99:                                               ; preds = %63
  %100 = icmp slt i32 %67, -1022
  br i1 %100, label %101, label %110

101:                                              ; preds = %99
  %102 = fmul double %88, 0x360000000000000
  %103 = add nuw nsw i32 %67, 969
  %104 = icmp ult i32 %67, -1991
  %105 = fmul double %102, 0x360000000000000
  %106 = tail call i32 @llvm.smax.i32(i32 %67, i32 -2960)
  %107 = add nsw i32 %106, 1938
  %108 = select i1 %104, double %105, double %102
  %109 = select i1 %104, i32 %107, i32 %103
  br label %110

110:                                              ; preds = %101, %99, %90
  %111 = phi double [ %88, %99 ], [ %97, %90 ], [ %108, %101 ]
  %112 = phi i32 [ %67, %99 ], [ %98, %90 ], [ %109, %101 ]
  %113 = add nsw i32 %112, 1023
  %114 = zext nneg i32 %113 to i64
  %115 = shl nuw nsw i64 %114, 52
  %116 = bitcast i64 %115 to double
  %117 = fmul double %111, %116
  br label %118

118:                                              ; preds = %45, %54, %56, %61, %110
  %119 = phi double [ %62, %61 ], [ %117, %110 ], [ %52, %45 ], [ 0.000000e+00, %56 ], [ 0x7FF0000000000000, %54 ]
  %120 = fsub double %50, %0
  %121 = fadd double %50, %0
  %122 = fmul double %120, %121
  %123 = fdiv double %47, %46
  %124 = fadd double %122, %123
  %125 = fcmp ord double %124, 0.000000e+00
  br i1 %125, label %126, label %190

126:                                              ; preds = %118
  %127 = fcmp ogt double %124, 0x40862E42FEFA39EF
  br i1 %127, label %190, label %128

128:                                              ; preds = %126
  %129 = fcmp olt double %124, 0xC0874910D52D3051
  br i1 %129, label %190, label %130

130:                                              ; preds = %128
  %131 = tail call noundef double @llvm.fabs.f64(double %124)
  %132 = fcmp olt double %131, 0x3C90000000000000
  br i1 %132, label %133, label %135

133:                                              ; preds = %130
  %134 = fadd double %124, 1.000000e+00
  br label %190

135:                                              ; preds = %130
  %136 = fmul double %124, 0x3FF71547652B82FE
  %137 = fadd double %136, 0x4338000000000000
  %138 = fadd double %137, 0xC338000000000000
  %139 = fptosi double %138 to i32
  %140 = fmul double %138, 0x3FE62E42FEE00000
  %141 = fsub double %124, %140
  %142 = fmul double %138, 0x3DEA39EF35793C76
  %143 = fsub double %141, %142
  %144 = fmul double %143, %143
  %145 = fmul double %144, 0x3E66376972BEA4D0
  %146 = fadd double %145, 0xBEBBBD41C5D26BF1
  %147 = fmul double %144, %146
  %148 = fadd double %147, 0x3F11566AAF25DE2C
  %149 = fmul double %144, %148
  %150 = fadd double %149, 0xBF66C16C16BEBD93
  %151 = fmul double %144, %150
  %152 = fadd double %151, 0x3FC555555555553E
  %153 = fmul double %144, %152
  %154 = fsub double %143, %153
  %155 = fmul double %143, %154
  %156 = fsub double 2.000000e+00, %154
  %157 = fdiv double %155, %156
  %158 = fsub double %142, %157
  %159 = fsub double %141, %158
  %160 = fadd double %159, 1.000000e+00
  %161 = icmp sgt i32 %139, 1023
  br i1 %161, label %162, label %171

162:                                              ; preds = %135
  %163 = fmul double %160, 0x7FE0000000000000
  %164 = add nsw i32 %139, -1023
  %165 = icmp ugt i32 %139, 2046
  %166 = fmul double %163, 0x7FE0000000000000
  %167 = tail call i32 @llvm.smin.i32(i32 %139, i32 3069)
  %168 = add nsw i32 %167, -2046
  %169 = select i1 %165, double %166, double %163
  %170 = select i1 %165, i32 %168, i32 %164
  br label %182

171:                                              ; preds = %135
  %172 = icmp slt i32 %139, -1022
  br i1 %172, label %173, label %182

173:                                              ; preds = %171
  %174 = fmul double %160, 0x360000000000000
  %175 = add nuw nsw i32 %139, 969
  %176 = icmp ult i32 %139, -1991
  %177 = fmul double %174, 0x360000000000000
  %178 = tail call i32 @llvm.smax.i32(i32 %139, i32 -2960)
  %179 = add nsw i32 %178, 1938
  %180 = select i1 %176, double %177, double %174
  %181 = select i1 %176, i32 %179, i32 %175
  br label %182

182:                                              ; preds = %173, %171, %162
  %183 = phi double [ %160, %171 ], [ %169, %162 ], [ %180, %173 ]
  %184 = phi i32 [ %139, %171 ], [ %170, %162 ], [ %181, %173 ]
  %185 = add nsw i32 %184, 1023
  %186 = zext nneg i32 %185 to i64
  %187 = shl nuw nsw i64 %186, 52
  %188 = bitcast i64 %187 to double
  %189 = fmul double %183, %188
  br label %190

190:                                              ; preds = %118, %126, %128, %133, %182
  %191 = phi double [ %134, %133 ], [ %189, %182 ], [ %124, %118 ], [ 0.000000e+00, %128 ], [ 0x7FF0000000000000, %126 ]
  %192 = fmul double %119, %191
  %193 = fdiv double %192, %0
  ret double %193
}

define internal double @dovy_gpu_erfc(double noundef %0) {
  %2 = fcmp ord double %0, 0.000000e+00
  br i1 %2, label %3, label %86

3:                                                ; preds = %1
  %4 = tail call noundef double @llvm.fabs.f64(double %0)
  %5 = fcmp olt double %4, 8.437500e-01
  br i1 %5, label %6, label %43

6:                                                ; preds = %3
  %7 = fcmp olt double %4, 0x3C70000000000000
  br i1 %7, label %8, label %10

8:                                                ; preds = %6
  %9 = fsub double 1.000000e+00, %0
  br label %86

10:                                               ; preds = %6
  %11 = fmul double %0, %0
  br label %12

12:                                               ; preds = %12, %10
  %13 = phi i32 [ %20, %12 ], [ 3, %10 ]
  %14 = phi double [ %19, %12 ], [ 0xBEF8EAD6120016AC, %10 ]
  %15 = fmul double %11, %14
  %16 = zext nneg i32 %13 to i64
  %17 = getelementptr inbounds double, ptr @pp, i64 %16
  %18 = load double, ptr %17, align 8
  %19 = fadd double %15, %18
  %20 = add nsw i32 %13, -1
  %21 = icmp eq i32 %13, 0
  br i1 %21, label %22, label %12

22:                                               ; preds = %12, %22
  %23 = phi i32 [ %30, %22 ], [ 4, %12 ]
  %24 = phi double [ %29, %22 ], [ 0xBED09C4342A26120, %12 ]
  %25 = fmul double %11, %24
  %26 = zext nneg i32 %23 to i64
  %27 = getelementptr inbounds double, ptr @qq, i64 %26
  %28 = load double, ptr %27, align 8
  %29 = fadd double %25, %28
  %30 = add nsw i32 %23, -1
  %31 = icmp eq i32 %23, 0
  br i1 %31, label %32, label %22

32:                                               ; preds = %22
  %33 = fdiv double %19, %29
  %34 = fcmp olt double %0, 2.500000e-01
  %35 = fmul double %33, %0
  br i1 %34, label %36, label %39

36:                                               ; preds = %32
  %37 = fadd double %35, %0
  %38 = fsub double 1.000000e+00, %37
  br label %86

39:                                               ; preds = %32
  %40 = fadd double %0, -5.000000e-01
  %41 = fadd double %40, %35
  %42 = fsub double 5.000000e-01, %41
  br label %86

43:                                               ; preds = %3
  %44 = fcmp olt double %4, 1.250000e+00
  br i1 %44, label %45, label %74

45:                                               ; preds = %43
  %46 = fadd double %4, -1.000000e+00
  br label %47

47:                                               ; preds = %47, %45
  %48 = phi i32 [ %55, %47 ], [ 5, %45 ]
  %49 = phi double [ %54, %47 ], [ 0xBF61BF380A96073F, %45 ]
  %50 = fmul double %46, %49
  %51 = zext nneg i32 %48 to i64
  %52 = getelementptr inbounds double, ptr @pa, i64 %51
  %53 = load double, ptr %52, align 8
  %54 = fadd double %50, %53
  %55 = add nsw i32 %48, -1
  %56 = icmp eq i32 %48, 0
  br i1 %56, label %57, label %47

57:                                               ; preds = %47, %57
  %58 = phi i32 [ %65, %57 ], [ 5, %47 ]
  %59 = phi double [ %64, %57 ], [ 0x3F888B545735151D, %47 ]
  %60 = fmul double %46, %59
  %61 = zext nneg i32 %58 to i64
  %62 = getelementptr inbounds double, ptr @qa, i64 %61
  %63 = load double, ptr %62, align 8
  %64 = fadd double %60, %63
  %65 = add nsw i32 %58, -1
  %66 = icmp eq i32 %58, 0
  br i1 %66, label %67, label %57

67:                                               ; preds = %57
  %68 = fdiv double %54, %64
  %69 = fcmp ult double %0, 0.000000e+00
  %70 = fsub double 0x3FC3D4FA80000000, %68
  %71 = fadd double %68, 0x3FEB0AC160000000
  %72 = fadd double %71, 1.000000e+00
  %73 = select i1 %69, double %72, double %70
  br label %86

74:                                               ; preds = %43
  %75 = fcmp olt double %4, 2.800000e+01
  br i1 %75, label %76, label %83

76:                                               ; preds = %74
  %77 = fcmp olt double %0, -6.000000e+00
  br i1 %77, label %86, label %78

78:                                               ; preds = %76
  %79 = fcmp ogt double %0, 0.000000e+00
  %80 = tail call fastcc double @erfc_tail(double noundef %4)
  %81 = fsub double 2.000000e+00, %80
  %82 = select i1 %79, double %80, double %81
  br label %86

83:                                               ; preds = %74
  %84 = fcmp ogt double %0, 0.000000e+00
  %85 = select i1 %84, double 0.000000e+00, double 2.000000e+00
  br label %86

86:                                               ; preds = %8, %67, %78, %83, %39, %36, %76, %1
  %87 = phi double [ %0, %1 ], [ %9, %8 ], [ %73, %67 ], [ %82, %78 ], [ %85, %83 ], [ %38, %36 ], [ %42, %39 ], [ 2.000000e+00, %76 ]
  ret double %87
}

define internal double @dovy_gpu_pow(double noundef %0, double noundef %1) {
  %3 = fcmp oeq double %1, 0.000000e+00
  %4 = fcmp oeq double %0, 1.000000e+00
  %5 = or i1 %4, %3
  br i1 %5, label %349, label %6

6:                                                ; preds = %2
  %7 = fcmp ord double %0, %1
  br i1 %7, label %10, label %8

8:                                                ; preds = %6
  %9 = fadd double %0, %1
  br label %349

10:                                               ; preds = %6
  %11 = tail call noundef double @llvm.fabs.f64(double %1)
  %12 = tail call noundef double @llvm.fabs.f64(double %0)
  %13 = fcmp oeq double %11, 0x7FF0000000000000
  br i1 %13, label %14, label %21

14:                                               ; preds = %10
  %15 = fcmp oeq double %12, 1.000000e+00
  br i1 %15, label %349, label %16

16:                                               ; preds = %14
  %17 = fcmp ogt double %12, 1.000000e+00
  %18 = fcmp ule double %1, 0.000000e+00
  %19 = xor i1 %17, %18
  %20 = select i1 %19, double 0x7FF0000000000000, double 0.000000e+00
  br label %349

21:                                               ; preds = %10
  %22 = fcmp olt double %11, 0x4330000000000000
  br i1 %22, label %23, label %32

23:                                               ; preds = %21
  %24 = fptosi double %1 to i64
  %25 = sitofp i64 %24 to double
  %26 = tail call double @llvm.fabs.f64(double %25)
  %27 = bitcast double %26 to i64
  %28 = bitcast double %1 to i64
  %29 = and i64 %28, -9223372036854775808
  %30 = or disjoint i64 %29, %27
  %31 = bitcast i64 %30 to double
  br label %32

32:                                               ; preds = %23, %21
  %33 = phi double [ %31, %23 ], [ %1, %21 ]
  %34 = fcmp oeq double %33, %1
  %35 = fcmp ult double %11, 0x4340000000000000
  %36 = and i1 %35, %34
  br i1 %36, label %37, label %54

37:                                               ; preds = %32
  %38 = fmul double %1, 5.000000e-01
  %39 = tail call noundef double @llvm.fabs.f64(double %38)
  %40 = fcmp olt double %39, 0x4330000000000000
  br i1 %40, label %41, label %50

41:                                               ; preds = %37
  %42 = fptosi double %38 to i64
  %43 = sitofp i64 %42 to double
  %44 = tail call double @llvm.fabs.f64(double %43)
  %45 = bitcast double %44 to i64
  %46 = bitcast double %38 to i64
  %47 = and i64 %46, -9223372036854775808
  %48 = or disjoint i64 %47, %45
  %49 = bitcast i64 %48 to double
  br label %50

50:                                               ; preds = %41, %37
  %51 = phi double [ %49, %41 ], [ %38, %37 ]
  %52 = fcmp une double %51, %38
  %53 = zext i1 %52 to i32
  br label %54

54:                                               ; preds = %32, %50
  %55 = phi i32 [ %53, %50 ], [ 0, %32 ]
  %56 = fcmp oeq double %0, 0.000000e+00
  br i1 %56, label %57, label %68

57:                                               ; preds = %54
  %58 = fcmp olt double %1, 0.000000e+00
  %59 = icmp eq i32 %55, 0
  br i1 %58, label %60, label %66

60:                                               ; preds = %57
  %61 = bitcast double %0 to i64
  %62 = and i64 %61, -9223372036854775808
  %63 = or disjoint i64 %62, 9218868437227405312
  %64 = bitcast i64 %63 to double
  %65 = select i1 %59, double 0x7FF0000000000000, double %64
  br label %349

66:                                               ; preds = %57
  %67 = select i1 %59, double 0.000000e+00, double %0
  br label %349

68:                                               ; preds = %54
  %69 = fcmp oeq double %12, 0x7FF0000000000000
  br i1 %69, label %70, label %79

70:                                               ; preds = %68
  %71 = fcmp olt double %1, 0.000000e+00
  %72 = select i1 %71, double 0.000000e+00, double 0x7FF0000000000000
  %73 = bitcast double %0 to i64
  %74 = icmp slt i64 %73, 0
  %75 = icmp ne i32 %55, 0
  %76 = select i1 %74, i1 %75, i1 false
  %77 = fneg double %72
  %78 = select i1 %76, double %77, double %72
  br label %349

79:                                               ; preds = %68
  %80 = bitcast double %0 to i64
  %81 = icmp sgt i64 %80, -1
  br i1 %81, label %98, label %82

82:                                               ; preds = %79
  br i1 %22, label %83, label %92

83:                                               ; preds = %82
  %84 = fptosi double %1 to i64
  %85 = sitofp i64 %84 to double
  %86 = tail call double @llvm.fabs.f64(double %85)
  %87 = bitcast double %86 to i64
  %88 = bitcast double %1 to i64
  %89 = and i64 %88, -9223372036854775808
  %90 = or disjoint i64 %89, %87
  %91 = bitcast i64 %90 to double
  br label %92

92:                                               ; preds = %82, %83
  %93 = phi double [ %91, %83 ], [ %1, %82 ]
  %94 = fcmp une double %93, %1
  br i1 %94, label %349, label %95

95:                                               ; preds = %92
  %96 = icmp eq i32 %55, 0
  %97 = select i1 %96, double 1.000000e+00, double -1.000000e+00
  br label %98

98:                                               ; preds = %95, %79
  %99 = phi double [ 1.000000e+00, %79 ], [ %97, %95 ]
  br i1 %22, label %100, label %109

100:                                              ; preds = %98
  %101 = fptosi double %1 to i64
  %102 = sitofp i64 %101 to double
  %103 = tail call double @llvm.fabs.f64(double %102)
  %104 = bitcast double %103 to i64
  %105 = bitcast double %1 to i64
  %106 = and i64 %105, -9223372036854775808
  %107 = or disjoint i64 %106, %104
  %108 = bitcast i64 %107 to double
  br label %109

109:                                              ; preds = %98, %100
  %110 = phi double [ %108, %100 ], [ %1, %98 ]
  %111 = fcmp oeq double %110, %1
  %112 = fcmp ole double %11, 4.000000e+00
  %113 = and i1 %112, %111
  br i1 %113, label %114, label %134

114:                                              ; preds = %109
  %115 = fptosi double %11 to i64
  %116 = icmp sgt i64 %115, 0
  br i1 %116, label %117, label %128

117:                                              ; preds = %114, %117
  %118 = phi i64 [ %126, %117 ], [ %115, %114 ]
  %119 = phi double [ %125, %117 ], [ %12, %114 ]
  %120 = phi double [ %124, %117 ], [ 1.000000e+00, %114 ]
  %121 = and i64 %118, 1
  %122 = icmp eq i64 %121, 0
  %123 = select i1 %122, double 1.000000e+00, double %119
  %124 = fmul double %120, %123
  %125 = fmul double %119, %119
  %126 = lshr i64 %118, 1
  %127 = icmp ult i64 %118, 2
  br i1 %127, label %128, label %117

128:                                              ; preds = %117, %114
  %129 = phi double [ 1.000000e+00, %114 ], [ %124, %117 ]
  %130 = fcmp olt double %1, 0.000000e+00
  %131 = fdiv double 1.000000e+00, %129
  %132 = select i1 %130, double %131, double %129
  %133 = fmul double %99, %132
  br label %349

134:                                              ; preds = %109
  %135 = fcmp olt double %12, 0x10000000000000
  %136 = fmul double %12, 0x4350000000000000
  %137 = select i1 %135, i32 -54, i32 0
  %138 = select i1 %135, double %136, double %12
  %139 = bitcast double %138 to i64
  %140 = lshr i64 %139, 52
  %141 = trunc i64 %140 to i32
  %142 = and i32 %141, 2047
  %143 = add nsw i32 %142, %137
  %144 = and i64 %139, 4503599627370495
  %145 = or disjoint i64 %144, 4607182418800017408
  %146 = bitcast i64 %145 to double
  %147 = fcmp ogt double %146, 0x3FF6A09E667F3BCD
  %148 = fmul double %146, 5.000000e-01
  %149 = select i1 %147, i32 -1022, i32 -1023
  %150 = add nsw i32 %143, %149
  %151 = select i1 %147, double %148, double %146
  %152 = sitofp i32 %150 to double
  %153 = bitcast double %151 to i64
  %154 = lshr i64 %153, 32
  %155 = trunc i64 %154 to i32
  %156 = fcmp ord double %151, 0.000000e+00
  br i1 %156, label %157, label %266

157:                                              ; preds = %134
  %158 = fcmp oeq double %151, 0.000000e+00
  br i1 %158, label %266, label %159

159:                                              ; preds = %157
  %160 = icmp sgt i64 %153, -1
  br i1 %160, label %161, label %266

161:                                              ; preds = %159
  %162 = fcmp oeq double %151, 0x7FF0000000000000
  br i1 %162, label %266, label %163

163:                                              ; preds = %161
  %164 = icmp ult i32 %155, 1048576
  %165 = fmul double %151, 0x4350000000000000
  %166 = bitcast double %165 to i64
  %167 = lshr i64 %166, 32
  %168 = trunc i64 %167 to i32
  %169 = select i1 %164, i32 %168, i32 %155
  %170 = select i1 %164, double %165, double %151
  %171 = lshr i32 %169, 20
  %172 = and i32 %169, 1048575
  %173 = add nuw nsw i32 %172, 614244
  %174 = and i32 %173, 1048576
  %175 = or disjoint i32 %174, %172
  %176 = xor i32 %175, 1072693248
  %177 = zext nneg i32 %176 to i64
  %178 = shl nuw nsw i64 %177, 32
  %179 = bitcast double %170 to i64
  %180 = and i64 %179, 4294967295
  %181 = or disjoint i64 %178, %180
  %182 = bitcast i64 %181 to double
  %183 = lshr i32 %173, 20
  %184 = select i1 %164, i32 -1077, i32 -1023
  %185 = add nsw i32 %171, %184
  %186 = add nsw i32 %185, %183
  %187 = fadd double %182, -1.000000e+00
  %188 = sitofp i32 %186 to double
  %189 = add i32 %169, 2
  %190 = and i32 %189, 1048575
  %191 = icmp ult i32 %190, 3
  br i1 %191, label %192, label %212

192:                                              ; preds = %163
  %193 = fcmp oeq double %187, 0.000000e+00
  br i1 %193, label %194, label %198

194:                                              ; preds = %192
  %195 = fmul double %188, 0x3FE62E42FEE00000
  %196 = fmul double %188, 0x3DEA39EF35793C76
  %197 = fadd double %195, %196
  br label %266

198:                                              ; preds = %192
  %199 = fmul double %187, %187
  %200 = fmul double %187, 0x3FD5555555555555
  %201 = fsub double 5.000000e-01, %200
  %202 = fmul double %199, %201
  %203 = icmp eq i32 %186, 0
  br i1 %203, label %204, label %206

204:                                              ; preds = %198
  %205 = fsub double %187, %202
  br label %266

206:                                              ; preds = %198
  %207 = fmul double %188, 0x3FE62E42FEE00000
  %208 = fmul double %188, 0x3DEA39EF35793C76
  %209 = fsub double %202, %208
  %210 = fsub double %209, %187
  %211 = fsub double %207, %210
  br label %266

212:                                              ; preds = %163
  %213 = fadd double %187, 2.000000e+00
  %214 = fdiv double %187, %213
  %215 = fmul double %214, %214
  %216 = add nsw i32 %172, -398458
  %217 = fmul double %215, %215
  %218 = sub nsw i32 440401, %172
  %219 = fmul double %217, 0x3FC39A09D078C69F
  %220 = fadd double %219, 0x3FCC71C51D8E78AF
  %221 = fmul double %217, %220
  %222 = fadd double %221, 0x3FD999999997FA04
  %223 = fmul double %217, %222
  %224 = fmul double %217, 0x3FC2F112DF3E5244
  %225 = fadd double %224, 0x3FC7466496CB03DE
  %226 = fmul double %217, %225
  %227 = fadd double %226, 0x3FD2492494229359
  %228 = fmul double %217, %227
  %229 = fadd double %228, 0x3FE5555555555593
  %230 = fmul double %215, %229
  %231 = or i32 %216, %218
  %232 = fadd double %223, %230
  %233 = icmp sgt i32 %231, 0
  br i1 %233, label %234, label %252

234:                                              ; preds = %212
  %235 = fmul double %187, 5.000000e-01
  %236 = fmul double %187, %235
  %237 = icmp eq i32 %186, 0
  br i1 %237, label %238, label %243

238:                                              ; preds = %234
  %239 = fadd double %236, %232
  %240 = fmul double %214, %239
  %241 = fsub double %240, %236
  %242 = fadd double %187, %241
  br label %266

243:                                              ; preds = %234
  %244 = fmul double %188, 0x3FE62E42FEE00000
  %245 = fadd double %236, %232
  %246 = fmul double %214, %245
  %247 = fmul double %188, 0x3DEA39EF35793C76
  %248 = fadd double %247, %246
  %249 = fsub double %236, %248
  %250 = fsub double %249, %187
  %251 = fsub double %244, %250
  br label %266

252:                                              ; preds = %212
  %253 = icmp eq i32 %186, 0
  br i1 %253, label %254, label %258

254:                                              ; preds = %252
  %255 = fsub double %187, %232
  %256 = fmul double %214, %255
  %257 = fsub double %187, %256
  br label %266

258:                                              ; preds = %252
  %259 = fmul double %188, 0x3FE62E42FEE00000
  %260 = fsub double %187, %232
  %261 = fmul double %214, %260
  %262 = fmul double %188, 0x3DEA39EF35793C76
  %263 = fsub double %261, %262
  %264 = fsub double %263, %187
  %265 = fsub double %259, %264
  br label %266

266:                                              ; preds = %134, %157, %159, %161, %194, %204, %206, %238, %243, %254, %258
  %267 = phi double [ %151, %134 ], [ 0x7FF0000000000000, %161 ], [ %197, %194 ], [ %205, %204 ], [ %211, %206 ], [ %242, %238 ], [ %251, %243 ], [ %257, %254 ], [ %265, %258 ], [ 0xFFF0000000000000, %157 ], [ 0x7FF8000000000000, %159 ]
  %268 = fmul double %152, 0x3FE62E42FEE00000
  %269 = fadd double %268, %267
  %270 = fsub double %268, %269
  %271 = fadd double %267, %270
  %272 = fmul double %152, 0x3DEA39EF35793C76
  %273 = fadd double %272, %271
  %274 = fmul double %269, %1
  %275 = fneg double %274
  %276 = tail call double @llvm.fma.f64(double %1, double %269, double %275)
  %277 = fmul double %273, %1
  %278 = fadd double %276, %277
  %279 = fcmp ord double %274, 0.000000e+00
  br i1 %279, label %280, label %344

280:                                              ; preds = %266
  %281 = fcmp ogt double %274, 0x40862E42FEFA39EF
  br i1 %281, label %344, label %282

282:                                              ; preds = %280
  %283 = fcmp olt double %274, 0xC0874910D52D3051
  br i1 %283, label %344, label %284

284:                                              ; preds = %282
  %285 = tail call noundef double @llvm.fabs.f64(double %274)
  %286 = fcmp olt double %285, 0x3C90000000000000
  br i1 %286, label %287, label %289

287:                                              ; preds = %284
  %288 = fadd double %274, 1.000000e+00
  br label %344

289:                                              ; preds = %284
  %290 = fmul double %274, 0x3FF71547652B82FE
  %291 = fadd double %290, 0x4338000000000000
  %292 = fadd double %291, 0xC338000000000000
  %293 = fptosi double %292 to i32
  %294 = fmul double %292, 0x3FE62E42FEE00000
  %295 = fsub double %274, %294
  %296 = fmul double %292, 0x3DEA39EF35793C76
  %297 = fsub double %295, %296
  %298 = fmul double %297, %297
  %299 = fmul double %298, 0x3E66376972BEA4D0
  %300 = fadd double %299, 0xBEBBBD41C5D26BF1
  %301 = fmul double %298, %300
  %302 = fadd double %301, 0x3F11566AAF25DE2C
  %303 = fmul double %298, %302
  %304 = fadd double %303, 0xBF66C16C16BEBD93
  %305 = fmul double %298, %304
  %306 = fadd double %305, 0x3FC555555555553E
  %307 = fmul double %298, %306
  %308 = fsub double %297, %307
  %309 = fmul double %297, %308
  %310 = fsub double 2.000000e+00, %308
  %311 = fdiv double %309, %310
  %312 = fsub double %296, %311
  %313 = fsub double %295, %312
  %314 = fadd double %313, 1.000000e+00
  %315 = icmp sgt i32 %293, 1023
  br i1 %315, label %316, label %325

316:                                              ; preds = %289
  %317 = fmul double %314, 0x7FE0000000000000
  %318 = add nsw i32 %293, -1023
  %319 = icmp ugt i32 %293, 2046
  %320 = fmul double %317, 0x7FE0000000000000
  %321 = tail call i32 @llvm.smin.i32(i32 %293, i32 3069)
  %322 = add nsw i32 %321, -2046
  %323 = select i1 %319, double %320, double %317
  %324 = select i1 %319, i32 %322, i32 %318
  br label %336

325:                                              ; preds = %289
  %326 = icmp slt i32 %293, -1022
  br i1 %326, label %327, label %336

327:                                              ; preds = %325
  %328 = fmul double %314, 0x360000000000000
  %329 = add nuw nsw i32 %293, 969
  %330 = icmp ult i32 %293, -1991
  %331 = fmul double %328, 0x360000000000000
  %332 = tail call i32 @llvm.smax.i32(i32 %293, i32 -2960)
  %333 = add nsw i32 %332, 1938
  %334 = select i1 %330, double %331, double %328
  %335 = select i1 %330, i32 %333, i32 %329
  br label %336

336:                                              ; preds = %327, %325, %316
  %337 = phi double [ %314, %325 ], [ %323, %316 ], [ %334, %327 ]
  %338 = phi i32 [ %293, %325 ], [ %324, %316 ], [ %335, %327 ]
  %339 = add nsw i32 %338, 1023
  %340 = zext nneg i32 %339 to i64
  %341 = shl nuw nsw i64 %340, 52
  %342 = bitcast i64 %341 to double
  %343 = fmul double %337, %342
  br label %344

344:                                              ; preds = %266, %280, %282, %287, %336
  %345 = phi double [ %288, %287 ], [ %343, %336 ], [ %274, %266 ], [ 0.000000e+00, %282 ], [ 0x7FF0000000000000, %280 ]
  %346 = fmul double %278, %345
  %347 = fadd double %345, %346
  %348 = fmul double %99, %347
  br label %349

349:                                              ; preds = %60, %92, %16, %14, %128, %344, %70, %66, %2, %8
  %350 = phi double [ %9, %8 ], [ 1.000000e+00, %2 ], [ %20, %16 ], [ 1.000000e+00, %14 ], [ %67, %66 ], [ %78, %70 ], [ %133, %128 ], [ %348, %344 ], [ %65, %60 ], [ 0x7FF8000000000000, %92 ]
  ret double %350
}

define internal float @dovy_gpu_expf(float noundef %0) {
  %2 = fcmp uno float %0, 0.000000e+00
  br i1 %2, label %32, label %3

3:                                                ; preds = %1
  %4 = fcmp ogt float %0, 0x40562E4300000000
  br i1 %4, label %32, label %5

5:                                                ; preds = %3
  %6 = fcmp olt float %0, 0xC059FE3680000000
  br i1 %6, label %32, label %7

7:                                                ; preds = %5
  %8 = fmul float %0, 0x3FF7154760000000
  %9 = fcmp olt float %8, 0.000000e+00
  %10 = select i1 %9, float -5.000000e-01, float 5.000000e-01
  %11 = fadd float %8, %10
  %12 = fptosi float %11 to i32
  %13 = sitofp i32 %12 to float
  %14 = tail call float @llvm.fma.f32(float %13, float 0xBFE62E4000000000, float %0)
  %15 = tail call float @llvm.fma.f32(float %13, float 0xBEB7F7D1C0000000, float %14)
  %16 = tail call float @llvm.fma.f32(float %15, float 0x3F56940000000000, float 0x3F8125EDC0000000)
  %17 = tail call float @llvm.fma.f32(float %16, float %15, float 0x3FA555B5A0000000)
  %18 = tail call float @llvm.fma.f32(float %17, float %15, float 0x3FC5554500000000)
  %19 = tail call float @llvm.fma.f32(float %18, float %15, float 0x3FDFFFFF60000000)
  %20 = tail call float @llvm.fma.f32(float %19, float %15, float 1.000000e+00)
  %21 = tail call float @llvm.fma.f32(float %20, float %15, float 1.000000e+00)
  %22 = sdiv i32 %12, 2
  %23 = shl i32 %22, 23
  %24 = add i32 %23, 1065353216
  %25 = bitcast i32 %24 to float
  %26 = fmul float %21, %25
  %27 = sub nsw i32 %12, %22
  %28 = shl i32 %27, 23
  %29 = add i32 %28, 1065353216
  %30 = bitcast i32 %29 to float
  %31 = fmul float %26, %30
  br label %32

32:                                               ; preds = %3, %5, %1, %7
  %33 = phi float [ %31, %7 ], [ %0, %1 ], [ 0.000000e+00, %5 ], [ 0x7FF0000000000000, %3 ]
  ret float %33
}

define internal float @dovy_gpu_logf(float noundef %0) {
  %2 = fcmp ogt float %0, 0.000000e+00
  br i1 %2, label %6, label %3

3:                                                ; preds = %1
  %4 = fcmp oeq float %0, 0.000000e+00
  %5 = select i1 %4, float 0xFFF0000000000000, float 0x7FF8000000000000
  br label %33

6:                                                ; preds = %1
  %7 = fcmp oeq float %0, 0x7FF0000000000000
  br i1 %7, label %33, label %8

8:                                                ; preds = %6
  %9 = fcmp olt float %0, 0x3810000000000000
  %10 = fmul float %0, 0x4160000000000000
  %11 = select i1 %9, float -2.300000e+01, float 0.000000e+00
  %12 = select i1 %9, float %10, float %0
  %13 = bitcast float %12 to i32
  %14 = add i32 %13, -1059760811
  %15 = ashr i32 %14, 23
  %16 = and i32 %14, -8388608
  %17 = sub i32 %13, %16
  %18 = bitcast i32 %17 to float
  %19 = fadd float %18, -1.000000e+00
  %20 = sitofp i32 %15 to float
  %21 = fadd float %11, %20
  %22 = fmul float %19, %19
  %23 = tail call float @llvm.fma.f32(float %19, float 0xBFC0AE0000000000, float 0x3FC2080000000000)
  %24 = tail call float @llvm.fma.f32(float %19, float 0xBFBF199000000000, float 0x3FC1E57400000000)
  %25 = tail call float @llvm.fma.f32(float %23, float %22, float %24)
  %26 = tail call float @llvm.fma.f32(float %25, float %19, float 0xBFC55B3620000000)
  %27 = tail call float @llvm.fma.f32(float %26, float %19, float 0x3FC99D8B20000000)
  %28 = tail call float @llvm.fma.f32(float %27, float %19, float 0xBFCFFFE020000000)
  %29 = tail call float @llvm.fma.f32(float %28, float %19, float 0x3FD5554FA0000000)
  %30 = tail call float @llvm.fma.f32(float %29, float %19, float -5.000000e-01)
  %31 = tail call float @llvm.fma.f32(float %30, float %22, float %19)
  %32 = tail call float @llvm.fma.f32(float %21, float 0x3FE62E4300000000, float %31)
  br label %33

33:                                               ; preds = %3, %6, %8
  %34 = phi float [ %32, %8 ], [ 0x7FF0000000000000, %6 ], [ %5, %3 ]
  ret float %34
}

define internal float @dovy_gpu_tanhf(float noundef %0) {
  %2 = tail call float @llvm.fabs.f32(float %0)
  %3 = fcmp olt float %2, 0x3FE3333340000000
  br i1 %3, label %4, label %13

4:                                                ; preds = %1
  %5 = fmul float %0, %0
  %6 = tail call float @llvm.fma.f32(float %5, float 0x3F61F73AA0000000, float 0xBF80DA6040000000)
  %7 = tail call float @llvm.fma.f32(float %6, float %5, float 0x3F963DD900000000)
  %8 = tail call float @llvm.fma.f32(float %7, float %5, float 0xBFAB9F5900000000)
  %9 = tail call float @llvm.fma.f32(float %8, float %5, float 0x3FC1110860000000)
  %10 = tail call float @llvm.fma.f32(float %9, float %5, float 0xBFD5555540000000)
  %11 = fmul float %5, %10
  %12 = tail call float @llvm.fma.f32(float %11, float %0, float %0)
  br label %59

13:                                               ; preds = %1
  %14 = fcmp ogt float %2, 0x4022333340000000
  br i1 %14, label %52, label %15

15:                                               ; preds = %13
  %16 = fmul float %2, 2.000000e+00
  %17 = fcmp uno float %16, 0.000000e+00
  br i1 %17, label %47, label %18

18:                                               ; preds = %15
  %19 = fcmp ogt float %16, 0x40562E4300000000
  br i1 %19, label %47, label %20

20:                                               ; preds = %18
  %21 = fcmp olt float %16, 0xC059FE3680000000
  br i1 %21, label %47, label %22

22:                                               ; preds = %20
  %23 = fmul float %16, 0x3FF7154760000000
  %24 = fcmp olt float %23, 0.000000e+00
  %25 = select i1 %24, float -5.000000e-01, float 5.000000e-01
  %26 = fadd float %23, %25
  %27 = fptosi float %26 to i32
  %28 = sitofp i32 %27 to float
  %29 = tail call float @llvm.fma.f32(float %28, float 0xBFE62E4000000000, float %16)
  %30 = tail call float @llvm.fma.f32(float %28, float 0xBEB7F7D1C0000000, float %29)
  %31 = tail call float @llvm.fma.f32(float %30, float 0x3F56940000000000, float 0x3F8125EDC0000000)
  %32 = tail call float @llvm.fma.f32(float %31, float %30, float 0x3FA555B5A0000000)
  %33 = tail call float @llvm.fma.f32(float %32, float %30, float 0x3FC5554500000000)
  %34 = tail call float @llvm.fma.f32(float %33, float %30, float 0x3FDFFFFF60000000)
  %35 = tail call float @llvm.fma.f32(float %34, float %30, float 1.000000e+00)
  %36 = tail call float @llvm.fma.f32(float %35, float %30, float 1.000000e+00)
  %37 = sdiv i32 %27, 2
  %38 = shl i32 %37, 23
  %39 = add i32 %38, 1065353216
  %40 = bitcast i32 %39 to float
  %41 = fmul float %36, %40
  %42 = sub nsw i32 %27, %37
  %43 = shl i32 %42, 23
  %44 = add i32 %43, 1065353216
  %45 = bitcast i32 %44 to float
  %46 = fmul float %41, %45
  br label %47

47:                                               ; preds = %15, %18, %20, %22
  %48 = phi float [ %46, %22 ], [ %16, %15 ], [ 0.000000e+00, %20 ], [ 0x7FF0000000000000, %18 ]
  %49 = fadd float %48, 1.000000e+00
  %50 = fdiv float 2.000000e+00, %49
  %51 = fsub float 1.000000e+00, %50
  br label %52

52:                                               ; preds = %13, %47
  %53 = phi float [ %51, %47 ], [ 1.000000e+00, %13 ]
  %54 = fcmp uno float %0, 0.000000e+00
  %55 = fcmp olt float %0, 0.000000e+00
  %56 = fneg float %53
  %57 = select i1 %55, float %56, float %53
  %58 = select i1 %54, float %0, float %57
  br label %59

59:                                               ; preds = %52, %4
  %60 = phi float [ %12, %4 ], [ %58, %52 ]
  ret float %60
}

define internal float @dovy_gpu_erff(float noundef %0) {
  %2 = tail call float @llvm.fabs.f32(float %0)
  %3 = fcmp uno float %0, 0.000000e+00
  br i1 %3, label %193, label %4

4:                                                ; preds = %1
  %5 = fcmp olt float %2, 8.437500e-01
  br i1 %5, label %6, label %28

6:                                                ; preds = %4
  %7 = fmul float %0, %0
  %8 = fmul float %7, 0x3EF8EAD620000000
  %9 = fsub float 0xBF77A29120000000, %8
  %10 = fmul float %7, %9
  %11 = fadd float %10, 0xBF9D2A51E0000000
  %12 = fmul float %7, %11
  %13 = fadd float %12, 0xBFD4CD7D60000000
  %14 = fmul float %7, %13
  %15 = fadd float %14, 0x3FC06EBA80000000
  %16 = fmul float %7, 0x3ED09C4340000000
  %17 = fsub float 0x3F215DC920000000, %16
  %18 = fmul float %7, %17
  %19 = fadd float %18, 0x3F74D022C0000000
  %20 = fmul float %7, %19
  %21 = fadd float %20, 0x3FB0A54C60000000
  %22 = fmul float %7, %21
  %23 = fadd float %22, 0x3FD97779C0000000
  %24 = fmul float %7, %23
  %25 = fadd float %24, 1.000000e+00
  %26 = fdiv float %15, %25
  %27 = tail call float @llvm.fma.f32(float %0, float %26, float %0)
  br label %193

28:                                               ; preds = %4
  %29 = fcmp olt float %2, 1.250000e+00
  br i1 %29, label %30, label %58

30:                                               ; preds = %28
  %31 = fadd float %2, -1.000000e+00
  %32 = fmul float %31, 0x3F61BF3800000000
  %33 = fsub float 0x3FA22A3660000000, %32
  %34 = fmul float %31, %33
  %35 = fadd float %34, 0xBFBC639840000000
  %36 = fmul float %31, %35
  %37 = fadd float %36, 0x3FD45FCA80000000
  %38 = fmul float %31, %37
  %39 = fadd float %38, 0xBFD7D24100000000
  %40 = fmul float %31, %39
  %41 = fadd float %40, 0x3FDA8D00A0000000
  %42 = fmul float %31, %41
  %43 = fadd float %42, 0xBF6359B8C0000000
  %44 = fmul float %31, 0x3F888B5460000000
  %45 = fadd float %44, 0x3F8BEDC260000000
  %46 = fmul float %31, %45
  %47 = fadd float %46, 0x3FC02660E0000000
  %48 = fmul float %31, %47
  %49 = fadd float %48, 0x3FB2635CE0000000
  %50 = fmul float %31, %49
  %51 = fadd float %50, 0x3FE14AF0A0000000
  %52 = fmul float %31, %51
  %53 = fadd float %52, 0x3FBB3E6620000000
  %54 = fmul float %31, %53
  %55 = fadd float %54, 1.000000e+00
  %56 = fdiv float %43, %55
  %57 = fadd float %56, 0x3FEB0AC160000000
  br label %188

58:                                               ; preds = %28
  %59 = fcmp olt float %2, 4.000000e+00
  br i1 %59, label %60, label %188

60:                                               ; preds = %58
  %61 = fmul float %0, %0
  %62 = fdiv float 1.000000e+00, %61
  %63 = fcmp olt float %2, 0x4006DB6DC0000000
  br i1 %63, label %64, label %83

64:                                               ; preds = %60
  %65 = fmul float %62, 0x4023A0EFC0000000
  %66 = fsub float 0xC054526560000000, %65
  %67 = fmul float %62, %66
  %68 = fadd float %67, 0xC067135CE0000000
  %69 = fmul float %62, %68
  %70 = fadd float %69, 0xC0644CB180000000
  %71 = fmul float %62, %70
  %72 = fadd float %71, 0xC04F300AE0000000
  %73 = fmul float %62, %72
  %74 = fadd float %73, 0xC0251E0440000000
  %75 = fmul float %62, %74
  %76 = fadd float %75, 0xBFE63416E0000000
  %77 = fmul float %62, %76
  %78 = fadd float %77, 0xBF84341260000000
  %79 = fmul float %62, 0x3FAEEFF2E0000000
  %80 = fsub float 0x401A47EF80000000, %79
  %81 = fmul float %62, %80
  %82 = fadd float %81, 0x405B28A3E0000000
  br label %98

83:                                               ; preds = %60
  %84 = fmul float %62, 0x407E384EA0000000
  %85 = fsub float 0xC090046160000000, %84
  %86 = fmul float %62, %85
  %87 = fadd float %86, 0xC083EC8820000000
  %88 = fmul float %62, %87
  %89 = fadd float %88, 0xC064145D40000000
  %90 = fmul float %62, %89
  %91 = fadd float %90, 0xC031C20960000000
  %92 = fmul float %62, %91
  %93 = fadd float %92, 0xBFE993BA80000000
  %94 = fmul float %62, %93
  %95 = fadd float %94, 0xBF84341240000000
  %96 = fmul float %62, 0x403670E240000000
  %97 = fsub float 0x407DA874E0000000, %96
  br label %98

98:                                               ; preds = %83, %64
  %99 = phi float [ %97, %83 ], [ %82, %64 ]
  %100 = phi float [ 0x40A3F219C0000000, %83 ], [ 0x407AD02160000000, %64 ]
  %101 = phi float [ 0x40A8FFB760000000, %83 ], [ 0x40842B1920000000, %64 ]
  %102 = phi float [ 0x409802EB20000000, %83 ], [ 0x407B290DE0000000, %64 ]
  %103 = phi float [ 0x40745CAE20000000, %83 ], [ 0x4061350C60000000, %64 ]
  %104 = phi float [ 0x403E568B20000000, %83 ], [ 0x4033A6B9C0000000, %64 ]
  %105 = phi float [ %95, %83 ], [ %78, %64 ]
  %106 = fmul float %62, %99
  %107 = fadd float %106, %100
  %108 = fmul float %62, %107
  %109 = fadd float %108, %101
  %110 = fmul float %62, %109
  %111 = fadd float %110, %102
  %112 = fmul float %62, %111
  %113 = fadd float %112, %103
  %114 = fmul float %62, %113
  %115 = fadd float %114, %104
  %116 = fmul float %62, %115
  %117 = fadd float %116, 1.000000e+00
  %118 = fneg float %61
  %119 = tail call float @llvm.fma.f32(float %0, float %0, float %118)
  %120 = fcmp uno float %61, 0.000000e+00
  br i1 %120, label %148, label %121

121:                                              ; preds = %98
  %122 = fcmp ogt float %61, 0x4059FE3680000000
  br i1 %122, label %148, label %123

123:                                              ; preds = %121
  %124 = fmul float %61, 0xBFF7154760000000
  %125 = fcmp olt float %124, 0.000000e+00
  %126 = select i1 %125, float -5.000000e-01, float 5.000000e-01
  %127 = fadd float %124, %126
  %128 = fptosi float %127 to i32
  %129 = sitofp i32 %128 to float
  %130 = tail call float @llvm.fma.f32(float %129, float 0xBFE62E4000000000, float %118)
  %131 = tail call float @llvm.fma.f32(float %129, float 0xBEB7F7D1C0000000, float %130)
  %132 = tail call float @llvm.fma.f32(float %131, float 0x3F56940000000000, float 0x3F8125EDC0000000)
  %133 = tail call float @llvm.fma.f32(float %132, float %131, float 0x3FA555B5A0000000)
  %134 = tail call float @llvm.fma.f32(float %133, float %131, float 0x3FC5554500000000)
  %135 = tail call float @llvm.fma.f32(float %134, float %131, float 0x3FDFFFFF60000000)
  %136 = tail call float @llvm.fma.f32(float %135, float %131, float 1.000000e+00)
  %137 = tail call float @llvm.fma.f32(float %136, float %131, float 1.000000e+00)
  %138 = sdiv i32 %128, 2
  %139 = shl i32 %138, 23
  %140 = add i32 %139, 1065353216
  %141 = bitcast i32 %140 to float
  %142 = fmul float %137, %141
  %143 = sub nsw i32 %128, %138
  %144 = shl i32 %143, 23
  %145 = add i32 %144, 1065353216
  %146 = bitcast i32 %145 to float
  %147 = fmul float %142, %146
  br label %148

148:                                              ; preds = %98, %121, %123
  %149 = phi float [ %147, %123 ], [ %118, %98 ], [ 0.000000e+00, %121 ]
  %150 = fdiv float %105, %117
  %151 = fadd float %150, -5.625000e-01
  %152 = fsub float %151, %119
  %153 = fcmp uno float %152, 0.000000e+00
  br i1 %153, label %183, label %154

154:                                              ; preds = %148
  %155 = fcmp ogt float %152, 0x40562E4300000000
  br i1 %155, label %183, label %156

156:                                              ; preds = %154
  %157 = fcmp olt float %152, 0xC059FE3680000000
  br i1 %157, label %183, label %158

158:                                              ; preds = %156
  %159 = fmul float %152, 0x3FF7154760000000
  %160 = fcmp olt float %159, 0.000000e+00
  %161 = select i1 %160, float -5.000000e-01, float 5.000000e-01
  %162 = fadd float %159, %161
  %163 = fptosi float %162 to i32
  %164 = sitofp i32 %163 to float
  %165 = tail call float @llvm.fma.f32(float %164, float 0xBFE62E4000000000, float %152)
  %166 = tail call float @llvm.fma.f32(float %164, float 0xBEB7F7D1C0000000, float %165)
  %167 = tail call float @llvm.fma.f32(float %166, float 0x3F56940000000000, float 0x3F8125EDC0000000)
  %168 = tail call float @llvm.fma.f32(float %167, float %166, float 0x3FA555B5A0000000)
  %169 = tail call float @llvm.fma.f32(float %168, float %166, float 0x3FC5554500000000)
  %170 = tail call float @llvm.fma.f32(float %169, float %166, float 0x3FDFFFFF60000000)
  %171 = tail call float @llvm.fma.f32(float %170, float %166, float 1.000000e+00)
  %172 = tail call float @llvm.fma.f32(float %171, float %166, float 1.000000e+00)
  %173 = sdiv i32 %163, 2
  %174 = shl i32 %173, 23
  %175 = add i32 %174, 1065353216
  %176 = bitcast i32 %175 to float
  %177 = fmul float %172, %176
  %178 = sub nsw i32 %163, %173
  %179 = shl i32 %178, 23
  %180 = add i32 %179, 1065353216
  %181 = bitcast i32 %180 to float
  %182 = fmul float %177, %181
  br label %183

183:                                              ; preds = %148, %154, %156, %158
  %184 = phi float [ %182, %158 ], [ %152, %148 ], [ 0.000000e+00, %156 ], [ 0x7FF0000000000000, %154 ]
  %185 = fmul float %149, %184
  %186 = fdiv float %185, %2
  %187 = fsub float 1.000000e+00, %186
  br label %188

188:                                              ; preds = %58, %183, %30
  %189 = phi float [ %57, %30 ], [ %187, %183 ], [ 1.000000e+00, %58 ]
  %190 = fcmp olt float %0, 0.000000e+00
  %191 = fneg float %189
  %192 = select i1 %190, float %191, float %189
  br label %193

193:                                              ; preds = %1, %188, %6
  %194 = phi float [ %27, %6 ], [ %192, %188 ], [ %0, %1 ]
  ret float %194
}

define internal float @dovy_gpu_truncf(float noundef %0) {
  %2 = bitcast float %0 to i32
  %3 = tail call float @llvm.fabs.f32(float %0)
  %4 = fcmp olt float %3, 0x4160000000000000
  %5 = fptosi float %3 to i32
  %6 = sitofp i32 %5 to float
  %7 = bitcast float %6 to i32
  %8 = and i32 %2, -2147483648
  %9 = or i32 %8, %7
  %10 = bitcast i32 %9 to float
  %11 = select i1 %4, float %10, float %0
  ret float %11
}

define internal float @dovy_gpu_floorf(float noundef %0) {
  %2 = bitcast float %0 to i32
  %3 = tail call float @llvm.fabs.f32(float %0)
  %4 = fcmp olt float %3, 0x4160000000000000
  %5 = fptosi float %3 to i32
  %6 = sitofp i32 %5 to float
  %7 = bitcast float %6 to i32
  %8 = and i32 %2, -2147483648
  %9 = or i32 %8, %7
  %10 = bitcast i32 %9 to float
  %11 = select i1 %4, float %10, float %0
  %12 = fcmp ogt float %11, %0
  %13 = fadd float %11, -1.000000e+00
  %14 = select i1 %12, float %13, float %11
  ret float %14
}

define internal float @dovy_gpu_ceilf(float noundef %0) {
  %2 = bitcast float %0 to i32
  %3 = tail call float @llvm.fabs.f32(float %0)
  %4 = fcmp olt float %3, 0x4160000000000000
  %5 = fptosi float %3 to i32
  %6 = sitofp i32 %5 to float
  %7 = bitcast float %6 to i32
  %8 = and i32 %2, -2147483648
  %9 = or i32 %8, %7
  %10 = bitcast i32 %9 to float
  %11 = select i1 %4, float %10, float %0
  %12 = fcmp olt float %11, %0
  %13 = fadd float %11, 1.000000e+00
  %14 = bitcast float %13 to i32
  %15 = or i32 %8, %14
  %16 = bitcast i32 %15 to float
  %17 = select i1 %12, float %16, float %11
  ret float %17
}

define internal float @dovy_gpu_roundf(float noundef %0) {
  %2 = bitcast float %0 to i32
  %3 = tail call float @llvm.fabs.f32(float %0)
  %4 = fcmp olt float %3, 0x4160000000000000
  %5 = fptosi float %3 to i32
  %6 = sitofp i32 %5 to float
  %7 = bitcast float %6 to i32
  %8 = and i32 %2, -2147483648
  %9 = or i32 %8, %7
  %10 = bitcast i32 %9 to float
  %11 = select i1 %4, float %10, float %0
  %12 = fsub float %0, %11
  %13 = tail call float @llvm.fabs.f32(float %12)
  %14 = fcmp ult float %13, 5.000000e-01
  %15 = or disjoint i32 %8, 1065353216
  %16 = bitcast i32 %15 to float
  %17 = select i1 %14, float -0.000000e+00, float %16
  %18 = fadd float %11, %17
  ret float %18
}

define internal float @dovy_gpu_exp2f(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = fcmp ord float %0, 0.000000e+00
  br i1 %3, label %4, label %111

4:                                                ; preds = %1
  %5 = fcmp ult float %0, 1.024000e+03
  br i1 %5, label %6, label %111

6:                                                ; preds = %4
  %7 = fcmp olt float %0, -1.080000e+03
  br i1 %7, label %111, label %8

8:                                                ; preds = %6
  %9 = fadd double %2, 0x4338000000000000
  %10 = fadd double %9, 0xC338000000000000
  %11 = fsub double %2, %10
  %12 = fmul double %11, 0x3FE62E42FEFA39EF
  %13 = fcmp ord double %12, 0.000000e+00
  br i1 %13, label %14, label %78

14:                                               ; preds = %8
  %15 = fcmp ogt double %12, 0x40862E42FEFA39EF
  br i1 %15, label %78, label %16

16:                                               ; preds = %14
  %17 = fcmp olt double %12, 0xC0874910D52D3051
  br i1 %17, label %78, label %18

18:                                               ; preds = %16
  %19 = tail call noundef double @llvm.fabs.f64(double %12)
  %20 = fcmp olt double %19, 0x3C90000000000000
  br i1 %20, label %21, label %23

21:                                               ; preds = %18
  %22 = fadd double %12, 1.000000e+00
  br label %78

23:                                               ; preds = %18
  %24 = fmul double %12, 0x3FF71547652B82FE
  %25 = fadd double %24, 0x4338000000000000
  %26 = fadd double %25, 0xC338000000000000
  %27 = fptosi double %26 to i32
  %28 = fmul double %26, 0x3FE62E42FEE00000
  %29 = fsub double %12, %28
  %30 = fmul double %26, 0x3DEA39EF35793C76
  %31 = fsub double %29, %30
  %32 = fmul double %31, %31
  %33 = fmul double %32, 0x3E66376972BEA4D0
  %34 = fadd double %33, 0xBEBBBD41C5D26BF1
  %35 = fmul double %32, %34
  %36 = fadd double %35, 0x3F11566AAF25DE2C
  %37 = fmul double %32, %36
  %38 = fadd double %37, 0xBF66C16C16BEBD93
  %39 = fmul double %32, %38
  %40 = fadd double %39, 0x3FC555555555553E
  %41 = fmul double %32, %40
  %42 = fsub double %31, %41
  %43 = fmul double %31, %42
  %44 = fsub double 2.000000e+00, %42
  %45 = fdiv double %43, %44
  %46 = fsub double %30, %45
  %47 = fsub double %29, %46
  %48 = fadd double %47, 1.000000e+00
  %49 = icmp sgt i32 %27, 1023
  br i1 %49, label %50, label %59

50:                                               ; preds = %23
  %51 = fmul double %48, 0x7FE0000000000000
  %52 = add nsw i32 %27, -1023
  %53 = icmp ugt i32 %27, 2046
  %54 = fmul double %51, 0x7FE0000000000000
  %55 = tail call i32 @llvm.smin.i32(i32 %27, i32 3069)
  %56 = add nsw i32 %55, -2046
  %57 = select i1 %53, double %54, double %51
  %58 = select i1 %53, i32 %56, i32 %52
  br label %70

59:                                               ; preds = %23
  %60 = icmp slt i32 %27, -1022
  br i1 %60, label %61, label %70

61:                                               ; preds = %59
  %62 = fmul double %48, 0x360000000000000
  %63 = add nuw nsw i32 %27, 969
  %64 = icmp ult i32 %27, -1991
  %65 = fmul double %62, 0x360000000000000
  %66 = tail call i32 @llvm.smax.i32(i32 %27, i32 -2960)
  %67 = add nsw i32 %66, 1938
  %68 = select i1 %64, double %65, double %62
  %69 = select i1 %64, i32 %67, i32 %63
  br label %70

70:                                               ; preds = %61, %59, %50
  %71 = phi double [ %48, %59 ], [ %57, %50 ], [ %68, %61 ]
  %72 = phi i32 [ %27, %59 ], [ %58, %50 ], [ %69, %61 ]
  %73 = add nsw i32 %72, 1023
  %74 = zext nneg i32 %73 to i64
  %75 = shl nuw nsw i64 %74, 52
  %76 = bitcast i64 %75 to double
  %77 = fmul double %71, %76
  br label %78

78:                                               ; preds = %70, %21, %16, %14, %8
  %79 = phi double [ %22, %21 ], [ %77, %70 ], [ %12, %8 ], [ 0.000000e+00, %16 ], [ 0x7FF0000000000000, %14 ]
  %80 = fptosi double %10 to i32
  %81 = icmp sgt i32 %80, 1023
  br i1 %81, label %82, label %91

82:                                               ; preds = %78
  %83 = fmul double %79, 0x7FE0000000000000
  %84 = add nsw i32 %80, -1023
  %85 = icmp ugt i32 %80, 2046
  %86 = fmul double %83, 0x7FE0000000000000
  %87 = tail call i32 @llvm.smin.i32(i32 %80, i32 3069)
  %88 = add nsw i32 %87, -2046
  %89 = select i1 %85, double %86, double %83
  %90 = select i1 %85, i32 %88, i32 %84
  br label %102

91:                                               ; preds = %78
  %92 = icmp slt i32 %80, -1022
  br i1 %92, label %93, label %102

93:                                               ; preds = %91
  %94 = fmul double %79, 0x360000000000000
  %95 = add nuw nsw i32 %80, 969
  %96 = icmp ult i32 %80, -1991
  %97 = fmul double %94, 0x360000000000000
  %98 = tail call i32 @llvm.smax.i32(i32 %80, i32 -2960)
  %99 = add nsw i32 %98, 1938
  %100 = select i1 %96, double %97, double %94
  %101 = select i1 %96, i32 %99, i32 %95
  br label %102

102:                                              ; preds = %93, %91, %82
  %103 = phi double [ %79, %91 ], [ %89, %82 ], [ %100, %93 ]
  %104 = phi i32 [ %80, %91 ], [ %90, %82 ], [ %101, %93 ]
  %105 = add nsw i32 %104, 1023
  %106 = zext nneg i32 %105 to i64
  %107 = shl nuw nsw i64 %106, 52
  %108 = bitcast i64 %107 to double
  %109 = fmul double %103, %108
  %110 = fptrunc double %109 to float
  br label %111

111:                                              ; preds = %1, %4, %6, %102
  %112 = phi float [ %110, %102 ], [ %0, %1 ], [ 0.000000e+00, %6 ], [ 0x7FF0000000000000, %4 ]
  ret float %112
}

define internal float @dovy_gpu_expm1f(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = tail call double @dovy_gpu_expm1(double noundef %2)
  %4 = fptrunc double %3 to float
  ret float %4
}

define internal float @dovy_gpu_log2f(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = tail call double @dovy_gpu_log2(double noundef %2)
  %4 = fptrunc double %3 to float
  ret float %4
}

define internal float @dovy_gpu_log10f(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = tail call double @dovy_gpu_log10(double noundef %2)
  %4 = fptrunc double %3 to float
  ret float %4
}

define internal float @dovy_gpu_log1pf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = fcmp ord float %0, 0.000000e+00
  br i1 %3, label %4, label %133

4:                                                ; preds = %1
  %5 = fcmp oeq float %0, -1.000000e+00
  br i1 %5, label %133, label %6

6:                                                ; preds = %4
  %7 = fcmp olt float %0, -1.000000e+00
  br i1 %7, label %133, label %8

8:                                                ; preds = %6
  %9 = fcmp oeq float %0, 0x7FF0000000000000
  br i1 %9, label %133, label %10

10:                                               ; preds = %8
  %11 = fadd double %2, 1.000000e+00
  %12 = fcmp oeq double %11, 1.000000e+00
  br i1 %12, label %133, label %13

13:                                               ; preds = %10
  %14 = bitcast double %11 to i64
  %15 = lshr i64 %14, 32
  %16 = trunc i64 %15 to i32
  %17 = fcmp ord double %11, 0.000000e+00
  br i1 %17, label %18, label %127

18:                                               ; preds = %13
  %19 = fcmp oeq double %11, 0.000000e+00
  br i1 %19, label %127, label %20

20:                                               ; preds = %18
  %21 = icmp sgt i64 %14, -1
  br i1 %21, label %22, label %127

22:                                               ; preds = %20
  %23 = fcmp oeq double %11, 0x7FF0000000000000
  br i1 %23, label %127, label %24

24:                                               ; preds = %22
  %25 = icmp ult i32 %16, 1048576
  %26 = fmul double %11, 0x4350000000000000
  %27 = bitcast double %26 to i64
  %28 = lshr i64 %27, 32
  %29 = trunc i64 %28 to i32
  %30 = select i1 %25, i32 %29, i32 %16
  %31 = select i1 %25, double %26, double %11
  %32 = lshr i32 %30, 20
  %33 = and i32 %30, 1048575
  %34 = add nuw nsw i32 %33, 614244
  %35 = and i32 %34, 1048576
  %36 = or disjoint i32 %35, %33
  %37 = xor i32 %36, 1072693248
  %38 = zext nneg i32 %37 to i64
  %39 = shl nuw nsw i64 %38, 32
  %40 = bitcast double %31 to i64
  %41 = and i64 %40, 4294967295
  %42 = or disjoint i64 %39, %41
  %43 = bitcast i64 %42 to double
  %44 = lshr i32 %34, 20
  %45 = select i1 %25, i32 -1077, i32 -1023
  %46 = add nsw i32 %32, %45
  %47 = add nsw i32 %46, %44
  %48 = fadd double %43, -1.000000e+00
  %49 = sitofp i32 %47 to double
  %50 = add i32 %30, 2
  %51 = and i32 %50, 1048575
  %52 = icmp ult i32 %51, 3
  br i1 %52, label %53, label %73

53:                                               ; preds = %24
  %54 = fcmp oeq double %48, 0.000000e+00
  br i1 %54, label %55, label %59

55:                                               ; preds = %53
  %56 = fmul double %49, 0x3FE62E42FEE00000
  %57 = fmul double %49, 0x3DEA39EF35793C76
  %58 = fadd double %56, %57
  br label %127

59:                                               ; preds = %53
  %60 = fmul double %48, %48
  %61 = fmul double %48, 0x3FD5555555555555
  %62 = fsub double 5.000000e-01, %61
  %63 = fmul double %60, %62
  %64 = icmp eq i32 %47, 0
  br i1 %64, label %65, label %67

65:                                               ; preds = %59
  %66 = fsub double %48, %63
  br label %127

67:                                               ; preds = %59
  %68 = fmul double %49, 0x3FE62E42FEE00000
  %69 = fmul double %49, 0x3DEA39EF35793C76
  %70 = fsub double %63, %69
  %71 = fsub double %70, %48
  %72 = fsub double %68, %71
  br label %127

73:                                               ; preds = %24
  %74 = fadd double %48, 2.000000e+00
  %75 = fdiv double %48, %74
  %76 = fmul double %75, %75
  %77 = add nsw i32 %33, -398458
  %78 = fmul double %76, %76
  %79 = sub nsw i32 440401, %33
  %80 = fmul double %78, 0x3FC39A09D078C69F
  %81 = fadd double %80, 0x3FCC71C51D8E78AF
  %82 = fmul double %78, %81
  %83 = fadd double %82, 0x3FD999999997FA04
  %84 = fmul double %78, %83
  %85 = fmul double %78, 0x3FC2F112DF3E5244
  %86 = fadd double %85, 0x3FC7466496CB03DE
  %87 = fmul double %78, %86
  %88 = fadd double %87, 0x3FD2492494229359
  %89 = fmul double %78, %88
  %90 = fadd double %89, 0x3FE5555555555593
  %91 = fmul double %76, %90
  %92 = or i32 %77, %79
  %93 = fadd double %84, %91
  %94 = icmp sgt i32 %92, 0
  br i1 %94, label %95, label %113

95:                                               ; preds = %73
  %96 = fmul double %48, 5.000000e-01
  %97 = fmul double %48, %96
  %98 = icmp eq i32 %47, 0
  br i1 %98, label %99, label %104

99:                                               ; preds = %95
  %100 = fadd double %97, %93
  %101 = fmul double %75, %100
  %102 = fsub double %101, %97
  %103 = fadd double %48, %102
  br label %127

104:                                              ; preds = %95
  %105 = fmul double %49, 0x3FE62E42FEE00000
  %106 = fadd double %97, %93
  %107 = fmul double %75, %106
  %108 = fmul double %49, 0x3DEA39EF35793C76
  %109 = fadd double %108, %107
  %110 = fsub double %97, %109
  %111 = fsub double %110, %48
  %112 = fsub double %105, %111
  br label %127

113:                                              ; preds = %73
  %114 = icmp eq i32 %47, 0
  br i1 %114, label %115, label %119

115:                                              ; preds = %113
  %116 = fsub double %48, %93
  %117 = fmul double %75, %116
  %118 = fsub double %48, %117
  br label %127

119:                                              ; preds = %113
  %120 = fmul double %49, 0x3FE62E42FEE00000
  %121 = fsub double %48, %93
  %122 = fmul double %75, %121
  %123 = fmul double %49, 0x3DEA39EF35793C76
  %124 = fsub double %122, %123
  %125 = fsub double %124, %48
  %126 = fsub double %120, %125
  br label %127

127:                                              ; preds = %119, %115, %104, %99, %67, %65, %55, %22, %20, %18, %13
  %128 = phi double [ %11, %13 ], [ 0x7FF0000000000000, %22 ], [ %58, %55 ], [ %66, %65 ], [ %72, %67 ], [ %103, %99 ], [ %112, %104 ], [ %118, %115 ], [ %126, %119 ], [ 0xFFF0000000000000, %18 ], [ 0x7FF8000000000000, %20 ]
  %129 = fadd double %11, -1.000000e+00
  %130 = fdiv double %2, %129
  %131 = fmul double %130, %128
  %132 = fptrunc double %131 to float
  br label %133

133:                                              ; preds = %1, %4, %6, %8, %10, %127
  %134 = phi float [ %0, %1 ], [ 0x7FF0000000000000, %8 ], [ %132, %127 ], [ %0, %10 ], [ 0xFFF0000000000000, %4 ], [ 0x7FF8000000000000, %6 ]
  ret float %134
}

define internal float @dovy_gpu_sinf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = fcmp ord float %0, 0.000000e+00
  br i1 %3, label %4, label %121

4:                                                ; preds = %1
  %5 = tail call noundef double @llvm.fabs.f64(double %2)
  %6 = fcmp oeq double %5, 0x7FF0000000000000
  br i1 %6, label %121, label %7

7:                                                ; preds = %4
  %8 = fcmp olt double %5, 0x3E40000000000000
  br i1 %8, label %121, label %9

9:                                                ; preds = %7
  %10 = fcmp ugt double %5, 0x3FE921FB54442D18
  br i1 %10, label %11, label %31

11:                                               ; preds = %9
  %12 = fmul double %2, 0x3FE45F306DC9C883
  %13 = fadd double %12, 0x4338000000000000
  %14 = fadd double %13, 0xC338000000000000
  %15 = fmul double %14, 0x3FF921FB54400000
  %16 = fsub double %2, %15
  %17 = fmul double %14, 0x3DD0B4611A600000
  %18 = fsub double %16, %17
  %19 = fmul double %14, 0x3BA3198A2E000000
  %20 = fsub double %18, %19
  %21 = fmul double %14, 0x397B839A252049C1
  %22 = fsub double %18, %20
  %23 = fsub double %22, %19
  %24 = fsub double %21, %23
  %25 = fsub double %20, %24
  %26 = fsub double %20, %25
  %27 = fsub double %26, %24
  %28 = fptosi double %14 to i64
  %29 = trunc i64 %28 to i32
  %30 = and i32 %29, 3
  br label %31

31:                                               ; preds = %11, %9
  %32 = phi double [ %25, %11 ], [ %2, %9 ]
  %33 = phi double [ %27, %11 ], [ 0.000000e+00, %9 ]
  %34 = phi i32 [ %30, %11 ], [ 0, %9 ]
  %35 = fmul double %32, %32
  %36 = fmul double %35, %35
  switch i32 %34, label %98 [
    i32 0, label %37
    i32 1, label %56
    i32 2, label %78
  ]

37:                                               ; preds = %31
  %38 = fmul double %35, 0x3EC71DE357B1FE7D
  %39 = fadd double %38, 0xBF2A01A019C161D5
  %40 = fmul double %35, %39
  %41 = fadd double %40, 0x3F8111111110F8A6
  %42 = fmul double %35, %36
  %43 = fmul double %35, 0x3DE5D93A5ACFD57C
  %44 = fadd double %43, 0xBE5AE5E68A2B9CEB
  %45 = fmul double %42, %44
  %46 = fadd double %45, %41
  %47 = fmul double %32, %35
  %48 = fmul double %33, 5.000000e-01
  %49 = fmul double %47, %46
  %50 = fsub double %48, %49
  %51 = fmul double %35, %50
  %52 = fsub double %51, %33
  %53 = fmul double %47, 0x3FC5555555555549
  %54 = fadd double %53, %52
  %55 = fsub double %32, %54
  br label %121

56:                                               ; preds = %31
  %57 = fmul double %35, 0x3EFA01A019CB1590
  %58 = fadd double %57, 0xBF56C16C16C15177
  %59 = fmul double %35, %58
  %60 = fadd double %59, 0x3FA555555555554C
  %61 = fmul double %35, %60
  %62 = fmul double %36, %36
  %63 = fmul double %35, 0x3DA8FAE9BE8838D4
  %64 = fsub double 0x3E21EE9EBDB4B1C4, %63
  %65 = fmul double %35, %64
  %66 = fadd double %65, 0xBE927E4F809C52AD
  %67 = fmul double %62, %66
  %68 = fadd double %61, %67
  %69 = fmul double %35, 5.000000e-01
  %70 = fsub double 1.000000e+00, %69
  %71 = fsub double 1.000000e+00, %70
  %72 = fsub double %71, %69
  %73 = fmul double %35, %68
  %74 = fmul double %32, %33
  %75 = fsub double %73, %74
  %76 = fadd double %72, %75
  %77 = fadd double %70, %76
  br label %121

78:                                               ; preds = %31
  %79 = fmul double %35, 0x3EC71DE357B1FE7D
  %80 = fadd double %79, 0xBF2A01A019C161D5
  %81 = fmul double %35, %80
  %82 = fadd double %81, 0x3F8111111110F8A6
  %83 = fmul double %35, %36
  %84 = fmul double %35, 0x3DE5D93A5ACFD57C
  %85 = fadd double %84, 0xBE5AE5E68A2B9CEB
  %86 = fmul double %83, %85
  %87 = fadd double %86, %82
  %88 = fmul double %32, %35
  %89 = fmul double %33, 5.000000e-01
  %90 = fmul double %88, %87
  %91 = fsub double %89, %90
  %92 = fmul double %35, %91
  %93 = fsub double %92, %33
  %94 = fmul double %88, 0x3FC5555555555549
  %95 = fadd double %94, %93
  %96 = fsub double %32, %95
  %97 = fneg double %96
  br label %121

98:                                               ; preds = %31
  %99 = fmul double %35, 0x3EFA01A019CB1590
  %100 = fadd double %99, 0xBF56C16C16C15177
  %101 = fmul double %35, %100
  %102 = fadd double %101, 0x3FA555555555554C
  %103 = fmul double %35, %102
  %104 = fmul double %36, %36
  %105 = fmul double %35, 0x3DA8FAE9BE8838D4
  %106 = fsub double 0x3E21EE9EBDB4B1C4, %105
  %107 = fmul double %35, %106
  %108 = fadd double %107, 0xBE927E4F809C52AD
  %109 = fmul double %104, %108
  %110 = fadd double %103, %109
  %111 = fmul double %35, 5.000000e-01
  %112 = fsub double 1.000000e+00, %111
  %113 = fsub double 1.000000e+00, %112
  %114 = fsub double %113, %111
  %115 = fmul double %35, %110
  %116 = fmul double %32, %33
  %117 = fsub double %115, %116
  %118 = fadd double %114, %117
  %119 = fadd double %112, %118
  %120 = fneg double %119
  br label %121

121:                                              ; preds = %1, %4, %7, %37, %56, %78, %98
  %122 = phi double [ %2, %7 ], [ 0x7FF8000000000000, %4 ], [ 0x7FF8000000000000, %1 ], [ %120, %98 ], [ %97, %78 ], [ %77, %56 ], [ %55, %37 ]
  %123 = fptrunc double %122 to float
  ret float %123
}

define internal float @dovy_gpu_cosf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = fcmp ord float %0, 0.000000e+00
  br i1 %3, label %4, label %121

4:                                                ; preds = %1
  %5 = tail call noundef double @llvm.fabs.f64(double %2)
  %6 = fcmp oeq double %5, 0x7FF0000000000000
  br i1 %6, label %121, label %7

7:                                                ; preds = %4
  %8 = fcmp olt double %5, 0x3E40000000000000
  br i1 %8, label %121, label %9

9:                                                ; preds = %7
  %10 = fcmp ugt double %5, 0x3FE921FB54442D18
  br i1 %10, label %11, label %31

11:                                               ; preds = %9
  %12 = fmul double %2, 0x3FE45F306DC9C883
  %13 = fadd double %12, 0x4338000000000000
  %14 = fadd double %13, 0xC338000000000000
  %15 = fmul double %14, 0x3FF921FB54400000
  %16 = fsub double %2, %15
  %17 = fmul double %14, 0x3DD0B4611A600000
  %18 = fsub double %16, %17
  %19 = fmul double %14, 0x3BA3198A2E000000
  %20 = fsub double %18, %19
  %21 = fmul double %14, 0x397B839A252049C1
  %22 = fsub double %18, %20
  %23 = fsub double %22, %19
  %24 = fsub double %21, %23
  %25 = fsub double %20, %24
  %26 = fsub double %20, %25
  %27 = fsub double %26, %24
  %28 = fptosi double %14 to i64
  %29 = trunc i64 %28 to i32
  %30 = and i32 %29, 3
  br label %31

31:                                               ; preds = %11, %9
  %32 = phi double [ %25, %11 ], [ %2, %9 ]
  %33 = phi double [ %27, %11 ], [ 0.000000e+00, %9 ]
  %34 = phi i32 [ %30, %11 ], [ 0, %9 ]
  %35 = fmul double %32, %32
  %36 = fmul double %35, %35
  switch i32 %34, label %102 [
    i32 0, label %37
    i32 1, label %59
    i32 2, label %79
  ]

37:                                               ; preds = %31
  %38 = fmul double %35, 0x3EFA01A019CB1590
  %39 = fadd double %38, 0xBF56C16C16C15177
  %40 = fmul double %35, %39
  %41 = fadd double %40, 0x3FA555555555554C
  %42 = fmul double %35, %41
  %43 = fmul double %36, %36
  %44 = fmul double %35, 0x3DA8FAE9BE8838D4
  %45 = fsub double 0x3E21EE9EBDB4B1C4, %44
  %46 = fmul double %35, %45
  %47 = fadd double %46, 0xBE927E4F809C52AD
  %48 = fmul double %43, %47
  %49 = fadd double %42, %48
  %50 = fmul double %35, 5.000000e-01
  %51 = fsub double 1.000000e+00, %50
  %52 = fsub double 1.000000e+00, %51
  %53 = fsub double %52, %50
  %54 = fmul double %35, %49
  %55 = fmul double %32, %33
  %56 = fsub double %54, %55
  %57 = fadd double %53, %56
  %58 = fadd double %51, %57
  br label %121

59:                                               ; preds = %31
  %60 = fmul double %35, 0x3EC71DE357B1FE7D
  %61 = fadd double %60, 0xBF2A01A019C161D5
  %62 = fmul double %35, %61
  %63 = fadd double %62, 0x3F8111111110F8A6
  %64 = fmul double %35, %36
  %65 = fmul double %35, 0x3DE5D93A5ACFD57C
  %66 = fadd double %65, 0xBE5AE5E68A2B9CEB
  %67 = fmul double %64, %66
  %68 = fadd double %67, %63
  %69 = fmul double %32, %35
  %70 = fmul double %33, 5.000000e-01
  %71 = fmul double %69, %68
  %72 = fsub double %70, %71
  %73 = fmul double %35, %72
  %74 = fsub double %73, %33
  %75 = fmul double %69, 0x3FC5555555555549
  %76 = fadd double %75, %74
  %77 = fsub double %32, %76
  %78 = fneg double %77
  br label %121

79:                                               ; preds = %31
  %80 = fmul double %35, 0x3EFA01A019CB1590
  %81 = fadd double %80, 0xBF56C16C16C15177
  %82 = fmul double %35, %81
  %83 = fadd double %82, 0x3FA555555555554C
  %84 = fmul double %35, %83
  %85 = fmul double %36, %36
  %86 = fmul double %35, 0x3DA8FAE9BE8838D4
  %87 = fsub double 0x3E21EE9EBDB4B1C4, %86
  %88 = fmul double %35, %87
  %89 = fadd double %88, 0xBE927E4F809C52AD
  %90 = fmul double %85, %89
  %91 = fadd double %84, %90
  %92 = fmul double %35, 5.000000e-01
  %93 = fsub double 1.000000e+00, %92
  %94 = fsub double 1.000000e+00, %93
  %95 = fsub double %94, %92
  %96 = fmul double %35, %91
  %97 = fmul double %32, %33
  %98 = fsub double %96, %97
  %99 = fadd double %95, %98
  %100 = fadd double %93, %99
  %101 = fneg double %100
  br label %121

102:                                              ; preds = %31
  %103 = fmul double %35, 0x3EC71DE357B1FE7D
  %104 = fadd double %103, 0xBF2A01A019C161D5
  %105 = fmul double %35, %104
  %106 = fadd double %105, 0x3F8111111110F8A6
  %107 = fmul double %35, %36
  %108 = fmul double %35, 0x3DE5D93A5ACFD57C
  %109 = fadd double %108, 0xBE5AE5E68A2B9CEB
  %110 = fmul double %107, %109
  %111 = fadd double %110, %106
  %112 = fmul double %32, %35
  %113 = fmul double %33, 5.000000e-01
  %114 = fmul double %112, %111
  %115 = fsub double %113, %114
  %116 = fmul double %35, %115
  %117 = fsub double %116, %33
  %118 = fmul double %112, 0x3FC5555555555549
  %119 = fadd double %118, %117
  %120 = fsub double %32, %119
  br label %121

121:                                              ; preds = %1, %4, %7, %37, %59, %79, %102
  %122 = phi double [ 1.000000e+00, %7 ], [ 0x7FF8000000000000, %4 ], [ 0x7FF8000000000000, %1 ], [ %120, %102 ], [ %101, %79 ], [ %78, %59 ], [ %58, %37 ]
  %123 = fptrunc double %122 to float
  ret float %123
}

define internal float @dovy_gpu_tanf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = fcmp ord float %0, 0.000000e+00
  br i1 %3, label %4, label %81

4:                                                ; preds = %1
  %5 = tail call noundef double @llvm.fabs.f64(double %2)
  %6 = fcmp oeq double %5, 0x7FF0000000000000
  br i1 %6, label %81, label %7

7:                                                ; preds = %4
  %8 = fcmp olt double %5, 0x3E40000000000000
  br i1 %8, label %81, label %9

9:                                                ; preds = %7
  %10 = fcmp ugt double %5, 0x3FE921FB54442D18
  br i1 %10, label %11, label %31

11:                                               ; preds = %9
  %12 = fmul double %2, 0x3FE45F306DC9C883
  %13 = fadd double %12, 0x4338000000000000
  %14 = fadd double %13, 0xC338000000000000
  %15 = fmul double %14, 0x3FF921FB54400000
  %16 = fsub double %2, %15
  %17 = fmul double %14, 0x3DD0B4611A600000
  %18 = fsub double %16, %17
  %19 = fmul double %14, 0x3BA3198A2E000000
  %20 = fsub double %18, %19
  %21 = fmul double %14, 0x397B839A252049C1
  %22 = fsub double %18, %20
  %23 = fsub double %22, %19
  %24 = fsub double %21, %23
  %25 = fsub double %20, %24
  %26 = fsub double %20, %25
  %27 = fsub double %26, %24
  %28 = fptosi double %14 to i64
  %29 = and i64 %28, 1
  %30 = icmp eq i64 %29, 0
  br label %31

31:                                               ; preds = %11, %9
  %32 = phi double [ %25, %11 ], [ %2, %9 ]
  %33 = phi double [ %27, %11 ], [ 0.000000e+00, %9 ]
  %34 = phi i1 [ %30, %11 ], [ true, %9 ]
  %35 = fmul double %32, %32
  %36 = fmul double %35, %35
  %37 = fmul double %35, 0x3EC71DE357B1FE7D
  %38 = fadd double %37, 0xBF2A01A019C161D5
  %39 = fmul double %35, %38
  %40 = fadd double %39, 0x3F8111111110F8A6
  %41 = fmul double %35, %36
  %42 = fmul double %35, 0x3DE5D93A5ACFD57C
  %43 = fadd double %42, 0xBE5AE5E68A2B9CEB
  %44 = fmul double %41, %43
  %45 = fadd double %44, %40
  %46 = fmul double %32, %35
  %47 = fmul double %33, 5.000000e-01
  %48 = fmul double %46, %45
  %49 = fsub double %47, %48
  %50 = fmul double %35, %49
  %51 = fsub double %50, %33
  %52 = fmul double %46, 0x3FC5555555555549
  %53 = fadd double %52, %51
  %54 = fsub double %32, %53
  %55 = fmul double %35, 0x3EFA01A019CB1590
  %56 = fadd double %55, 0xBF56C16C16C15177
  %57 = fmul double %35, %56
  %58 = fadd double %57, 0x3FA555555555554C
  %59 = fmul double %35, %58
  %60 = fmul double %36, %36
  %61 = fmul double %35, 0x3DA8FAE9BE8838D4
  %62 = fsub double 0x3E21EE9EBDB4B1C4, %61
  %63 = fmul double %35, %62
  %64 = fadd double %63, 0xBE927E4F809C52AD
  %65 = fmul double %60, %64
  %66 = fadd double %59, %65
  %67 = fmul double %35, 5.000000e-01
  %68 = fsub double 1.000000e+00, %67
  %69 = fsub double 1.000000e+00, %68
  %70 = fsub double %69, %67
  %71 = fmul double %35, %66
  %72 = fmul double %32, %33
  %73 = fsub double %71, %72
  %74 = fadd double %70, %73
  %75 = fadd double %68, %74
  br i1 %34, label %79, label %76

76:                                               ; preds = %31
  %77 = fneg double %75
  %78 = fdiv double %77, %54
  br label %81

79:                                               ; preds = %31
  %80 = fdiv double %54, %75
  br label %81

81:                                               ; preds = %1, %4, %7, %76, %79
  %82 = phi double [ %2, %7 ], [ 0x7FF8000000000000, %4 ], [ 0x7FF8000000000000, %1 ], [ %78, %76 ], [ %80, %79 ]
  %83 = fptrunc double %82 to float
  ret float %83
}

define internal float @dovy_gpu_asinf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = fcmp ord float %0, 0.000000e+00
  br i1 %3, label %4, label %14

4:                                                ; preds = %1
  %5 = tail call noundef double @llvm.fabs.f64(double %2)
  %6 = fcmp ogt double %5, 1.000000e+00
  br i1 %6, label %14, label %7

7:                                                ; preds = %4
  %8 = fsub double 1.000000e+00, %2
  %9 = fadd double %2, 1.000000e+00
  %10 = fmul double %8, %9
  %11 = tail call double @llvm.sqrt.f64(double %10)
  %12 = tail call double @dovy_gpu_atan2(double noundef %2, double noundef %11)
  %13 = fptrunc double %12 to float
  br label %14

14:                                               ; preds = %1, %4, %7
  %15 = phi float [ %13, %7 ], [ %0, %1 ], [ 0x7FF8000000000000, %4 ]
  ret float %15
}

define internal float @dovy_gpu_acosf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = fcmp ord float %0, 0.000000e+00
  br i1 %3, label %4, label %14

4:                                                ; preds = %1
  %5 = tail call noundef double @llvm.fabs.f64(double %2)
  %6 = fcmp ogt double %5, 1.000000e+00
  br i1 %6, label %14, label %7

7:                                                ; preds = %4
  %8 = fsub double 1.000000e+00, %2
  %9 = fadd double %2, 1.000000e+00
  %10 = fmul double %8, %9
  %11 = tail call double @llvm.sqrt.f64(double %10)
  %12 = tail call double @dovy_gpu_atan2(double noundef %11, double noundef %2)
  %13 = fptrunc double %12 to float
  br label %14

14:                                               ; preds = %1, %4, %7
  %15 = phi float [ %13, %7 ], [ %0, %1 ], [ 0x7FF8000000000000, %4 ]
  ret float %15
}

define internal float @dovy_gpu_atanf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = fcmp ord float %0, 0.000000e+00
  br i1 %3, label %4, label %78

4:                                                ; preds = %1
  %5 = tail call noundef double @llvm.fabs.f64(double %2)
  %6 = fcmp ult double %5, 0x4410000000000000
  br i1 %6, label %9, label %7

7:                                                ; preds = %4
  %8 = tail call double @llvm.copysign.f64(double 0x3FF921FB54442D18, double %2)
  br label %78

9:                                                ; preds = %4
  %10 = fcmp olt double %5, 4.375000e-01
  br i1 %10, label %11, label %13

11:                                               ; preds = %9
  %12 = fcmp olt double %5, 0x3E40000000000000
  br i1 %12, label %78, label %35

13:                                               ; preds = %9
  %14 = fcmp olt double %5, 1.187500e+00
  br i1 %14, label %15, label %26

15:                                               ; preds = %13
  %16 = fcmp olt double %5, 6.875000e-01
  br i1 %16, label %17, label %22

17:                                               ; preds = %15
  %18 = fmul double %5, 2.000000e+00
  %19 = fadd double %18, -1.000000e+00
  %20 = fadd double %5, 2.000000e+00
  %21 = fdiv double %19, %20
  br label %35

22:                                               ; preds = %15
  %23 = fadd double %5, -1.000000e+00
  %24 = fadd double %5, 1.000000e+00
  %25 = fdiv double %23, %24
  br label %35

26:                                               ; preds = %13
  %27 = fcmp olt double %5, 2.437500e+00
  br i1 %27, label %28, label %33

28:                                               ; preds = %26
  %29 = fadd double %5, -1.500000e+00
  %30 = fmul double %5, 1.500000e+00
  %31 = fadd double %30, 1.000000e+00
  %32 = fdiv double %29, %31
  br label %35

33:                                               ; preds = %26
  %34 = fdiv double -1.000000e+00, %5
  br label %35

35:                                               ; preds = %33, %28, %22, %17, %11
  %36 = phi i64 [ 0, %17 ], [ 1, %22 ], [ 2, %28 ], [ 3, %33 ], [ 4294967295, %11 ]
  %37 = phi double [ %21, %17 ], [ %25, %22 ], [ %32, %28 ], [ %34, %33 ], [ %2, %11 ]
  %38 = fmul double %37, %37
  %39 = fmul double %38, %38
  %40 = fmul double %39, 0x3F90AD3AE322DA11
  %41 = fadd double %40, 0x3FA97B4B24760DEB
  %42 = fmul double %39, %41
  %43 = fadd double %42, 0x3FB10D66A0D03D51
  %44 = fmul double %39, %43
  %45 = fadd double %44, 0x3FB745CDC54C206E
  %46 = fmul double %39, %45
  %47 = fadd double %46, 0x3FC24924920083FF
  %48 = fmul double %39, %47
  %49 = fadd double %48, 0x3FD555555555550D
  %50 = fmul double %38, %49
  %51 = fmul double %39, 0x3FA2B4442C6A6C2F
  %52 = fsub double 0xBFADDE2D52DEFD9A, %51
  %53 = fmul double %39, %52
  %54 = fadd double %53, 0xBFB3B0F2AF749A6D
  %55 = fmul double %39, %54
  %56 = fadd double %55, 0xBFBC71C6FE231671
  %57 = fmul double %39, %56
  %58 = fadd double %57, 0xBFC999999998EBC4
  %59 = fmul double %39, %58
  br i1 %10, label %60, label %64

60:                                               ; preds = %35
  %61 = fadd double %59, %50
  %62 = fmul double %37, %61
  %63 = fsub double %37, %62
  br label %78

64:                                               ; preds = %35
  %65 = getelementptr inbounds [4 x double], ptr @dovy_gpu_atan.atanhi, i64 0, i64 %36
  %66 = load double, ptr %65, align 8
  %67 = fadd double %59, %50
  %68 = fmul double %37, %67
  %69 = getelementptr inbounds [4 x double], ptr @dovy_gpu_atan.atanlo, i64 0, i64 %36
  %70 = load double, ptr %69, align 8
  %71 = fsub double %68, %70
  %72 = fsub double %71, %37
  %73 = fsub double %66, %72
  %74 = fneg double %73
  %75 = bitcast float %0 to i32
  %76 = icmp slt i32 %75, 0
  %77 = select i1 %76, double %74, double %73
  br label %78

78:                                               ; preds = %1, %7, %11, %60, %64
  %79 = phi double [ %2, %1 ], [ %8, %7 ], [ %2, %11 ], [ %63, %60 ], [ %77, %64 ]
  %80 = fptrunc double %79 to float
  ret float %80
}

define internal float @dovy_gpu_sinhf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = fcmp ord float %0, 0.000000e+00
  br i1 %3, label %4, label %99

4:                                                ; preds = %1
  %5 = tail call noundef double @llvm.fabs.f64(double %2)
  %6 = bitcast double %2 to i64
  %7 = and i64 %6, -9223372036854775808
  %8 = or disjoint i64 %7, 4602678819172646912
  %9 = bitcast i64 %8 to double
  %10 = fcmp olt double %5, 0x3E30000000000000
  br i1 %10, label %99, label %11

11:                                               ; preds = %4
  %12 = fcmp olt double %5, 7.090000e+02
  br i1 %12, label %13, label %29

13:                                               ; preds = %11
  %14 = tail call double @dovy_gpu_expm1(double noundef %5)
  %15 = fcmp olt double %5, 1.000000e+00
  br i1 %15, label %16, label %22

16:                                               ; preds = %13
  %17 = fmul double %14, 2.000000e+00
  %18 = fmul double %14, %14
  %19 = fadd double %14, 1.000000e+00
  %20 = fdiv double %18, %19
  %21 = fsub double %17, %20
  br label %26

22:                                               ; preds = %13
  %23 = fadd double %14, 1.000000e+00
  %24 = fdiv double %14, %23
  %25 = fadd double %14, %24
  br label %26

26:                                               ; preds = %22, %16
  %27 = phi double [ %21, %16 ], [ %25, %22 ]
  %28 = fmul double %27, %9
  br label %99

29:                                               ; preds = %11
  %30 = fmul double %5, 5.000000e-01
  %31 = fcmp ord double %30, 0.000000e+00
  br i1 %31, label %32, label %95

32:                                               ; preds = %29
  %33 = fcmp ogt double %30, 0x40862E42FEFA39EF
  br i1 %33, label %95, label %34

34:                                               ; preds = %32
  %35 = fcmp olt double %30, 0xC0874910D52D3051
  br i1 %35, label %95, label %36

36:                                               ; preds = %34
  %37 = fcmp olt double %30, 0x3C90000000000000
  br i1 %37, label %38, label %40

38:                                               ; preds = %36
  %39 = fadd double %30, 1.000000e+00
  br label %95

40:                                               ; preds = %36
  %41 = fmul double %30, 0x3FF71547652B82FE
  %42 = fadd double %41, 0x4338000000000000
  %43 = fadd double %42, 0xC338000000000000
  %44 = fptosi double %43 to i32
  %45 = fmul double %43, 0x3FE62E42FEE00000
  %46 = fsub double %30, %45
  %47 = fmul double %43, 0x3DEA39EF35793C76
  %48 = fsub double %46, %47
  %49 = fmul double %48, %48
  %50 = fmul double %49, 0x3E66376972BEA4D0
  %51 = fadd double %50, 0xBEBBBD41C5D26BF1
  %52 = fmul double %49, %51
  %53 = fadd double %52, 0x3F11566AAF25DE2C
  %54 = fmul double %49, %53
  %55 = fadd double %54, 0xBF66C16C16BEBD93
  %56 = fmul double %49, %55
  %57 = fadd double %56, 0x3FC555555555553E
  %58 = fmul double %49, %57
  %59 = fsub double %48, %58
  %60 = fmul double %48, %59
  %61 = fsub double 2.000000e+00, %59
  %62 = fdiv double %60, %61
  %63 = fsub double %47, %62
  %64 = fsub double %46, %63
  %65 = fadd double %64, 1.000000e+00
  %66 = icmp sgt i32 %44, 1023
  br i1 %66, label %67, label %76

67:                                               ; preds = %40
  %68 = fmul double %65, 0x7FE0000000000000
  %69 = add nsw i32 %44, -1023
  %70 = icmp ugt i32 %44, 2046
  %71 = fmul double %68, 0x7FE0000000000000
  %72 = tail call i32 @llvm.smin.i32(i32 %44, i32 3069)
  %73 = add nsw i32 %72, -2046
  %74 = select i1 %70, double %71, double %68
  %75 = select i1 %70, i32 %73, i32 %69
  br label %87

76:                                               ; preds = %40
  %77 = icmp slt i32 %44, -1022
  br i1 %77, label %78, label %87

78:                                               ; preds = %76
  %79 = fmul double %65, 0x360000000000000
  %80 = add nuw nsw i32 %44, 969
  %81 = icmp ult i32 %44, -1991
  %82 = fmul double %79, 0x360000000000000
  %83 = tail call i32 @llvm.smax.i32(i32 %44, i32 -2960)
  %84 = add nsw i32 %83, 1938
  %85 = select i1 %81, double %82, double %79
  %86 = select i1 %81, i32 %84, i32 %80
  br label %87

87:                                               ; preds = %78, %76, %67
  %88 = phi double [ %65, %76 ], [ %74, %67 ], [ %85, %78 ]
  %89 = phi i32 [ %44, %76 ], [ %75, %67 ], [ %86, %78 ]
  %90 = add nsw i32 %89, 1023
  %91 = zext nneg i32 %90 to i64
  %92 = shl nuw nsw i64 %91, 52
  %93 = bitcast i64 %92 to double
  %94 = fmul double %88, %93
  br label %95

95:                                               ; preds = %87, %38, %34, %32, %29
  %96 = phi double [ %39, %38 ], [ %94, %87 ], [ %30, %29 ], [ 0.000000e+00, %34 ], [ 0x7FF0000000000000, %32 ]
  %97 = fmul double %96, %9
  %98 = fmul double %96, %97
  br label %99

99:                                               ; preds = %1, %4, %26, %95
  %100 = phi double [ %2, %1 ], [ %28, %26 ], [ %98, %95 ], [ %2, %4 ]
  %101 = fptrunc double %100 to float
  ret float %101
}

define internal float @dovy_gpu_coshf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = tail call double @dovy_gpu_cosh(double noundef %2)
  %4 = fptrunc double %3 to float
  ret float %4
}

define internal float @dovy_gpu_asinhf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = tail call double @dovy_gpu_asinh(double noundef %2)
  %4 = fptrunc double %3 to float
  ret float %4
}

define internal float @dovy_gpu_acoshf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = tail call double @dovy_gpu_acosh(double noundef %2)
  %4 = fptrunc double %3 to float
  ret float %4
}

define internal float @dovy_gpu_atanhf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = fcmp ord float %0, 0.000000e+00
  br i1 %3, label %4, label %167

4:                                                ; preds = %1
  %5 = tail call noundef double @llvm.fabs.f64(double %2)
  %6 = fcmp ogt double %5, 1.000000e+00
  br i1 %6, label %167, label %7

7:                                                ; preds = %4
  %8 = fcmp oeq double %5, 1.000000e+00
  br i1 %8, label %9, label %14

9:                                                ; preds = %7
  %10 = bitcast double %2 to i64
  %11 = and i64 %10, -9223372036854775808
  %12 = or disjoint i64 %11, 9218868437227405312
  %13 = bitcast i64 %12 to double
  br label %167

14:                                               ; preds = %7
  %15 = fcmp olt double %5, 0x3E30000000000000
  br i1 %15, label %167, label %16

16:                                               ; preds = %14
  %17 = fcmp olt double %5, 5.000000e-01
  %18 = fadd double %5, %5
  br i1 %17, label %19, label %24

19:                                               ; preds = %16
  %20 = fmul double %5, %18
  %21 = fsub double 1.000000e+00, %5
  %22 = fdiv double %20, %21
  %23 = fadd double %18, %22
  br label %27

24:                                               ; preds = %16
  %25 = fsub double 1.000000e+00, %5
  %26 = fdiv double %18, %25
  br label %27

27:                                               ; preds = %24, %19
  %28 = phi double [ %26, %24 ], [ %23, %19 ]
  %29 = fcmp ord double %28, 0.000000e+00
  br i1 %29, label %30, label %158

30:                                               ; preds = %27
  %31 = fcmp oeq double %28, -1.000000e+00
  br i1 %31, label %158, label %32

32:                                               ; preds = %30
  %33 = fcmp olt double %28, -1.000000e+00
  br i1 %33, label %158, label %34

34:                                               ; preds = %32
  %35 = fcmp oeq double %28, 0x7FF0000000000000
  br i1 %35, label %158, label %36

36:                                               ; preds = %34
  %37 = fadd double %28, 1.000000e+00
  %38 = fcmp oeq double %37, 1.000000e+00
  br i1 %38, label %158, label %39

39:                                               ; preds = %36
  %40 = bitcast double %37 to i64
  %41 = lshr i64 %40, 32
  %42 = trunc i64 %41 to i32
  %43 = fcmp ord double %37, 0.000000e+00
  br i1 %43, label %44, label %153

44:                                               ; preds = %39
  %45 = fcmp oeq double %37, 0.000000e+00
  br i1 %45, label %153, label %46

46:                                               ; preds = %44
  %47 = icmp sgt i64 %40, -1
  br i1 %47, label %48, label %153

48:                                               ; preds = %46
  %49 = fcmp oeq double %37, 0x7FF0000000000000
  br i1 %49, label %153, label %50

50:                                               ; preds = %48
  %51 = icmp ult i32 %42, 1048576
  %52 = fmul double %37, 0x4350000000000000
  %53 = bitcast double %52 to i64
  %54 = lshr i64 %53, 32
  %55 = trunc i64 %54 to i32
  %56 = select i1 %51, i32 %55, i32 %42
  %57 = select i1 %51, double %52, double %37
  %58 = lshr i32 %56, 20
  %59 = and i32 %56, 1048575
  %60 = add nuw nsw i32 %59, 614244
  %61 = and i32 %60, 1048576
  %62 = or disjoint i32 %61, %59
  %63 = xor i32 %62, 1072693248
  %64 = zext nneg i32 %63 to i64
  %65 = shl nuw nsw i64 %64, 32
  %66 = bitcast double %57 to i64
  %67 = and i64 %66, 4294967295
  %68 = or disjoint i64 %65, %67
  %69 = bitcast i64 %68 to double
  %70 = lshr i32 %60, 20
  %71 = select i1 %51, i32 -1077, i32 -1023
  %72 = add nsw i32 %58, %71
  %73 = add nsw i32 %72, %70
  %74 = fadd double %69, -1.000000e+00
  %75 = sitofp i32 %73 to double
  %76 = add i32 %56, 2
  %77 = and i32 %76, 1048575
  %78 = icmp ult i32 %77, 3
  br i1 %78, label %79, label %99

79:                                               ; preds = %50
  %80 = fcmp oeq double %74, 0.000000e+00
  br i1 %80, label %81, label %85

81:                                               ; preds = %79
  %82 = fmul double %75, 0x3FE62E42FEE00000
  %83 = fmul double %75, 0x3DEA39EF35793C76
  %84 = fadd double %82, %83
  br label %153

85:                                               ; preds = %79
  %86 = fmul double %74, %74
  %87 = fmul double %74, 0x3FD5555555555555
  %88 = fsub double 5.000000e-01, %87
  %89 = fmul double %86, %88
  %90 = icmp eq i32 %73, 0
  br i1 %90, label %91, label %93

91:                                               ; preds = %85
  %92 = fsub double %74, %89
  br label %153

93:                                               ; preds = %85
  %94 = fmul double %75, 0x3FE62E42FEE00000
  %95 = fmul double %75, 0x3DEA39EF35793C76
  %96 = fsub double %89, %95
  %97 = fsub double %96, %74
  %98 = fsub double %94, %97
  br label %153

99:                                               ; preds = %50
  %100 = fadd double %74, 2.000000e+00
  %101 = fdiv double %74, %100
  %102 = fmul double %101, %101
  %103 = add nsw i32 %59, -398458
  %104 = fmul double %102, %102
  %105 = sub nsw i32 440401, %59
  %106 = fmul double %104, 0x3FC39A09D078C69F
  %107 = fadd double %106, 0x3FCC71C51D8E78AF
  %108 = fmul double %104, %107
  %109 = fadd double %108, 0x3FD999999997FA04
  %110 = fmul double %104, %109
  %111 = fmul double %104, 0x3FC2F112DF3E5244
  %112 = fadd double %111, 0x3FC7466496CB03DE
  %113 = fmul double %104, %112
  %114 = fadd double %113, 0x3FD2492494229359
  %115 = fmul double %104, %114
  %116 = fadd double %115, 0x3FE5555555555593
  %117 = fmul double %102, %116
  %118 = or i32 %103, %105
  %119 = fadd double %110, %117
  %120 = icmp sgt i32 %118, 0
  br i1 %120, label %121, label %139

121:                                              ; preds = %99
  %122 = fmul double %74, 5.000000e-01
  %123 = fmul double %74, %122
  %124 = icmp eq i32 %73, 0
  br i1 %124, label %125, label %130

125:                                              ; preds = %121
  %126 = fadd double %123, %119
  %127 = fmul double %101, %126
  %128 = fsub double %127, %123
  %129 = fadd double %74, %128
  br label %153

130:                                              ; preds = %121
  %131 = fmul double %75, 0x3FE62E42FEE00000
  %132 = fadd double %123, %119
  %133 = fmul double %101, %132
  %134 = fmul double %75, 0x3DEA39EF35793C76
  %135 = fadd double %134, %133
  %136 = fsub double %123, %135
  %137 = fsub double %136, %74
  %138 = fsub double %131, %137
  br label %153

139:                                              ; preds = %99
  %140 = icmp eq i32 %73, 0
  br i1 %140, label %141, label %145

141:                                              ; preds = %139
  %142 = fsub double %74, %119
  %143 = fmul double %101, %142
  %144 = fsub double %74, %143
  br label %153

145:                                              ; preds = %139
  %146 = fmul double %75, 0x3FE62E42FEE00000
  %147 = fsub double %74, %119
  %148 = fmul double %101, %147
  %149 = fmul double %75, 0x3DEA39EF35793C76
  %150 = fsub double %148, %149
  %151 = fsub double %150, %74
  %152 = fsub double %146, %151
  br label %153

153:                                              ; preds = %145, %141, %130, %125, %93, %91, %81, %48, %46, %44, %39
  %154 = phi double [ %37, %39 ], [ 0x7FF0000000000000, %48 ], [ %84, %81 ], [ %92, %91 ], [ %98, %93 ], [ %129, %125 ], [ %138, %130 ], [ %144, %141 ], [ %152, %145 ], [ 0xFFF0000000000000, %44 ], [ 0x7FF8000000000000, %46 ]
  %155 = fadd double %37, -1.000000e+00
  %156 = fdiv double %28, %155
  %157 = fmul double %156, %154
  br label %158

158:                                              ; preds = %27, %30, %32, %34, %36, %153
  %159 = phi double [ %28, %27 ], [ 0x7FF0000000000000, %34 ], [ %157, %153 ], [ %28, %36 ], [ 0xFFF0000000000000, %30 ], [ 0x7FF8000000000000, %32 ]
  %160 = fmul double %159, 5.000000e-01
  %161 = tail call double @llvm.fabs.f64(double %160)
  %162 = bitcast double %161 to i64
  %163 = bitcast double %2 to i64
  %164 = and i64 %163, -9223372036854775808
  %165 = or disjoint i64 %164, %162
  %166 = bitcast i64 %165 to double
  br label %167

167:                                              ; preds = %1, %4, %9, %14, %158
  %168 = phi double [ %2, %1 ], [ %13, %9 ], [ %166, %158 ], [ %2, %14 ], [ 0x7FF8000000000000, %4 ]
  %169 = fptrunc double %168 to float
  ret float %169
}

define internal float @dovy_gpu_cbrtf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = fcmp ueq float %0, 0.000000e+00
  br i1 %3, label %48, label %4

4:                                                ; preds = %1
  %5 = tail call noundef double @llvm.fabs.f64(double %2)
  %6 = fcmp oeq double %5, 0x7FF0000000000000
  br i1 %6, label %48, label %7

7:                                                ; preds = %4
  %8 = fcmp olt double %5, 0x170000000000000
  %9 = fmul double %5, 0x52B0000000000000
  %10 = select i1 %8, double %9, double %5
  %11 = bitcast double %10 to i64
  %12 = lshr i64 %11, 32
  %13 = trunc i64 %12 to i32
  %14 = udiv i32 %13, 3
  %15 = add nuw nsw i32 %14, 715094163
  %16 = zext nneg i32 %15 to i64
  %17 = shl nuw nsw i64 %16, 32
  %18 = bitcast i64 %17 to double
  br label %36

19:                                               ; preds = %36
  %20 = select i1 %8, double 0x39B0000000000000, double 1.000000e+00
  %21 = fmul double %45, %45
  %22 = fmul double %45, %21
  %23 = fsub double %22, %10
  %24 = fmul double %45, 3.000000e+00
  %25 = fmul double %45, %24
  %26 = fdiv double %23, %25
  %27 = fsub double %45, %26
  %28 = fmul double %20, %27
  %29 = tail call double @llvm.fabs.f64(double %28)
  %30 = bitcast double %29 to i64
  %31 = bitcast double %2 to i64
  %32 = and i64 %31, -9223372036854775808
  %33 = or disjoint i64 %32, %30
  %34 = bitcast i64 %33 to double
  %35 = fptrunc double %34 to float
  br label %48

36:                                               ; preds = %36, %7
  %37 = phi i32 [ 0, %7 ], [ %46, %36 ]
  %38 = phi double [ %18, %7 ], [ %45, %36 ]
  %39 = fmul double %38, %38
  %40 = fmul double %38, %39
  %41 = fsub double %40, %10
  %42 = fmul double %38, 3.000000e+00
  %43 = fmul double %38, %42
  %44 = fdiv double %41, %43
  %45 = fsub double %38, %44
  %46 = add nuw nsw i32 %37, 1
  %47 = icmp eq i32 %46, 5
  br i1 %47, label %19, label %36

48:                                               ; preds = %1, %4, %19
  %49 = phi float [ %35, %19 ], [ %0, %4 ], [ %0, %1 ]
  ret float %49
}

define internal noundef float @dovy_gpu_fabsf(float noundef %0) {
  %2 = tail call float @llvm.fabs.f32(float %0)
  ret float %2
}

define internal float @dovy_gpu_erfcf(float noundef %0) {
  %2 = fpext float %0 to double
  %3 = fcmp ord float %0, 0.000000e+00
  br i1 %3, label %4, label %87

4:                                                ; preds = %1
  %5 = tail call noundef double @llvm.fabs.f64(double %2)
  %6 = fcmp olt double %5, 8.437500e-01
  br i1 %6, label %7, label %44

7:                                                ; preds = %4
  %8 = fcmp olt double %5, 0x3C70000000000000
  br i1 %8, label %9, label %11

9:                                                ; preds = %7
  %10 = fsub double 1.000000e+00, %2
  br label %87

11:                                               ; preds = %7
  %12 = fmul double %2, %2
  br label %13

13:                                               ; preds = %13, %11
  %14 = phi i32 [ %21, %13 ], [ 3, %11 ]
  %15 = phi double [ %20, %13 ], [ 0xBEF8EAD6120016AC, %11 ]
  %16 = fmul double %12, %15
  %17 = zext nneg i32 %14 to i64
  %18 = getelementptr inbounds double, ptr @pp, i64 %17
  %19 = load double, ptr %18, align 8
  %20 = fadd double %16, %19
  %21 = add nsw i32 %14, -1
  %22 = icmp eq i32 %14, 0
  br i1 %22, label %23, label %13

23:                                               ; preds = %13, %23
  %24 = phi i32 [ %31, %23 ], [ 4, %13 ]
  %25 = phi double [ %30, %23 ], [ 0xBED09C4342A26120, %13 ]
  %26 = fmul double %12, %25
  %27 = zext nneg i32 %24 to i64
  %28 = getelementptr inbounds double, ptr @qq, i64 %27
  %29 = load double, ptr %28, align 8
  %30 = fadd double %26, %29
  %31 = add nsw i32 %24, -1
  %32 = icmp eq i32 %24, 0
  br i1 %32, label %33, label %23

33:                                               ; preds = %23
  %34 = fdiv double %20, %30
  %35 = fcmp olt float %0, 2.500000e-01
  %36 = fmul double %34, %2
  br i1 %35, label %37, label %40

37:                                               ; preds = %33
  %38 = fadd double %36, %2
  %39 = fsub double 1.000000e+00, %38
  br label %87

40:                                               ; preds = %33
  %41 = fadd double %2, -5.000000e-01
  %42 = fadd double %41, %36
  %43 = fsub double 5.000000e-01, %42
  br label %87

44:                                               ; preds = %4
  %45 = fcmp olt double %5, 1.250000e+00
  br i1 %45, label %46, label %75

46:                                               ; preds = %44
  %47 = fadd double %5, -1.000000e+00
  br label %48

48:                                               ; preds = %48, %46
  %49 = phi i32 [ %56, %48 ], [ 5, %46 ]
  %50 = phi double [ %55, %48 ], [ 0xBF61BF380A96073F, %46 ]
  %51 = fmul double %47, %50
  %52 = zext nneg i32 %49 to i64
  %53 = getelementptr inbounds double, ptr @pa, i64 %52
  %54 = load double, ptr %53, align 8
  %55 = fadd double %51, %54
  %56 = add nsw i32 %49, -1
  %57 = icmp eq i32 %49, 0
  br i1 %57, label %58, label %48

58:                                               ; preds = %48, %58
  %59 = phi i32 [ %66, %58 ], [ 5, %48 ]
  %60 = phi double [ %65, %58 ], [ 0x3F888B545735151D, %48 ]
  %61 = fmul double %47, %60
  %62 = zext nneg i32 %59 to i64
  %63 = getelementptr inbounds double, ptr @qa, i64 %62
  %64 = load double, ptr %63, align 8
  %65 = fadd double %61, %64
  %66 = add nsw i32 %59, -1
  %67 = icmp eq i32 %59, 0
  br i1 %67, label %68, label %58

68:                                               ; preds = %58
  %69 = fdiv double %55, %65
  %70 = fcmp ult float %0, 0.000000e+00
  %71 = fsub double 0x3FC3D4FA80000000, %69
  %72 = fadd double %69, 0x3FEB0AC160000000
  %73 = fadd double %72, 1.000000e+00
  %74 = select i1 %70, double %73, double %71
  br label %87

75:                                               ; preds = %44
  %76 = fcmp olt double %5, 2.800000e+01
  br i1 %76, label %77, label %84

77:                                               ; preds = %75
  %78 = fcmp olt float %0, -6.000000e+00
  br i1 %78, label %87, label %79

79:                                               ; preds = %77
  %80 = fcmp ogt float %0, 0.000000e+00
  %81 = tail call fastcc double @erfc_tail(double noundef %5)
  %82 = fsub double 2.000000e+00, %81
  %83 = select i1 %80, double %81, double %82
  br label %87

84:                                               ; preds = %75
  %85 = fcmp ogt float %0, 0.000000e+00
  %86 = select i1 %85, double 0.000000e+00, double 2.000000e+00
  br label %87

87:                                               ; preds = %1, %9, %37, %40, %68, %77, %79, %84
  %88 = phi double [ %2, %1 ], [ %10, %9 ], [ %74, %68 ], [ %83, %79 ], [ %86, %84 ], [ %39, %37 ], [ %43, %40 ], [ 2.000000e+00, %77 ]
  %89 = fptrunc double %88 to float
  ret float %89
}

define internal float @dovy_gpu_powf(float noundef %0, float noundef %1) {
  %3 = fpext float %0 to double
  %4 = fpext float %1 to double
  %5 = tail call double @dovy_gpu_pow(double noundef %3, double noundef %4)
  %6 = fptrunc double %5 to float
  ret float %6
}

define internal float @dovy_gpu_atan2f(float noundef %0, float noundef %1) {
  %3 = fpext float %0 to double
  %4 = fpext float %1 to double
  %5 = tail call double @dovy_gpu_atan2(double noundef %3, double noundef %4)
  %6 = fptrunc double %5 to float
  ret float %6
}
